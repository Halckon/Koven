//! Only the new physical bypass; ordinary named loop witnesses are separate.
use super::*;
use crate::ssa::model::PlaceAccess;
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        UnitLoweringFacts, check_compilation_unit_ownership, owned_compilation_unit_view,
    },
    parser::parse_file,
    source::SourceMap,
    type_checking::{
        UnitItemId, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

const WRAPPED: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean, flags: List<Boolean>) {
            var f: () -> Unit = { read(xs) }
            if (flag) { for (_ in flags) { f = ({ read(ys) }) } }
            val used = f()
        }";

#[test]
fn ordinary_wrapped_direct_verifies_actual_skipped_holder_without_provider() {
    for (rooted, other_source_error) in [(false, false), (true, false), (true, true)] {
        check_source(WRAPPED, rooted, other_source_error, false);
    }
    let near = WRAPPED.replace("val used = f()", "val used = f()\nval extra = f()");
    check_source(&near, true, false, true);
}

fn check_source(text: &str, rooted: bool, other_source_error: bool, near: bool) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("main.ko", text).unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    let other = other_source_error.then(|| {
        sources
            .add_source(
                "z/bad.ko",
                "package z\nfun consume(own x: String) {}\nfun bad(x: String) { consume(x) }",
            )
            .unwrap()
    });
    let other_file = other.map(|id| parse_file(&sources, &lex(&sources, id).unwrap()).unwrap());
    let mut inputs = vec![if rooted {
        SourceUnitInput::new("root", "main.ko", source, &parsed)
    } else {
        SourceUnitInput::memory_document(source, &parsed)
    }];
    if let Some((id, file)) = other.zip(other_file.as_ref()) {
        inputs.push(SourceUnitInput::new("root", "z/bad.ko", id, file));
    }
    let (name_env, env) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &env).unwrap();
    complete_compilation_unit_types(&sources, &inputs, &names, &env, &typed).unwrap();
    let typed = typed.validate().unwrap();
    let owner = index
        .declarations()
        .iter()
        .find(|decl| decl.name() == "run")
        .unwrap();
    let item = UnitItemId::new(owner.source_unit(), owner.root());
    let candidate =
        check_compilation_unit_ownership(&sources, &inputs, &names, &env, &typed).unwrap();
    if near {
        assert!(
            candidate
                .diagnostics()
                .iter()
                .any(|diag| diag.code().to_string() == "L0164"
                    && diag.primary_span().source_id() == source)
        );
        assert!(!candidate.requires_named_owned_body(item));
        assert!(candidate.validate().is_err());
        return;
    }
    if let Some(other) = other {
        for (id, code) in [(source, "L0164"), (other, "L0133")] {
            assert!(candidate.diagnostics().iter().any(
                |diag| diag.code().to_string() == code && diag.primary_span().source_id() == id
            ));
        }
        assert!(!candidate.requires_named_owned_body(item));
        assert!(
            candidate.drops().is_empty()
                && candidate.iterations().is_empty()
                && candidate.loans().is_empty()
                && candidate.validate().is_err()
        );
        return;
    }
    assert!(
        candidate.requires_named_owned_body(item),
        "{:?}",
        candidate.diagnostics()
    );
    let valid = candidate.validate().unwrap();
    let view =
        owned_compilation_unit_view(&sources, &inputs, &names, &env, &typed, &valid).unwrap();
    let (program, function) =
        crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, owner.id()).unwrap();
    verify_program(&program).unwrap();
    let run = program
        .module(function.module())
        .unwrap()
        .function(function)
        .unwrap();
    check_skip(run);
}

fn check_skip(run: &Function) {
    let entry = run.block(run.entry_block().unwrap()).unwrap();
    let [xs, ys, EntityId::Loan(flag), EntityId::Loan(flags)] = entry.parameters.as_slice() else {
        panic!("actual two owned roots and two borrowed formals");
    };
    let term = entry.terminator.as_ref().unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &term.kind
    else {
        panic!("actual solo outer Boolean guard");
    };
    let read = run
        .instructions
        .iter()
        .find(|op| {
            op.operation
                == Operation::Read {
                    source: PlaceAccess::Loan(*flag),
                }
        })
        .unwrap();
    assert_eq!(read.block, entry.id);
    assert_eq!(read.results, [EntityId::Value(*condition)]);
    let (_, holder, child, _) = run
        .instructions
        .iter()
        .filter_map(formed)
        .find(|(op, ..)| op.block == entry.id)
        .unwrap();
    assert_eq!(capture_root(run, child), *xs);
    let skip = run.block(when_false.target).unwrap();
    assert!(matches!(
        skip.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return { .. }
    ));
    let [
        EntityId::Value(unused),
        EntityId::Value(holder),
        EntityId::Value(backing),
    ] = [
        map(run, when_false, *ys),
        map(run, when_false, holder),
        map(run, when_false, *xs),
    ]
    else {
        panic!("actual forwarded owned roots and retained holder");
    };
    assert!(!when_false.arguments.contains(&EntityId::Loan(*flags)));
    let ops = skip
        .instructions
        .iter()
        .map(|id| &run.instruction(*id).unwrap().operation)
        .collect::<Vec<_>>();
    let [
        Operation::Drop { owner: a },
        Operation::CallableInvoke {
            callable,
            arguments,
        },
        Operation::Drop { owner: b },
        Operation::Drop { owner: c },
    ] = ops.as_slice()
    else {
        panic!("only branch release and inherited terminal, no provider/selector ops: {ops:?}");
    };
    assert_eq!((*a, *callable, *b, *c), (unused, holder, holder, backing));
    assert!(arguments.is_empty());
    let protecting = run.instructions.iter().find(|op| matches!(op.operation,
        Operation::SharedReborrow { source } if EntityId::Loan(source) == map(run, when_true, EntityId::Loan(*flags))
    )).expect("actual protection only on entered path");
    assert_eq!(protecting.block, when_true.target);
}

#[test]
fn ordinary_wrapped_direct_native_retires_false_and_true_roots_in_order() {
    // Nonempty flags on both edges: false must skip the provider, not
    // merely observe an empty collection. The exact run body is unchanged.
    for (flag, first, last) in [(false, 22, 11), (true, 11, 22)] {
        let text = format!(
            "{WRAPPED}\nfun drive(): Unit {{ val flags = listOf(true, false, true); run(listOf(11), listOf(22), {flag}, flags) }}"
        );
        eprintln!("wrapped native flag={flag}, root release {first} -> {last}");
        super::super::check_native_driver(&text, true, first, last);
    }
}
