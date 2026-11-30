//! Ordinary explicit Continue preserves the exact source-qualified header roles.
use super::*;
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        UnitLoweringFacts, check_compilation_unit_ownership, owned_compilation_unit_view,
    },
    parser::parse_file,
    source::SourceMap,
    type_checking::{
        UnitExpressionId, UnitItemId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

const CONTINUED: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) {
                var f: () -> Unit = { read(xs) }
                for (_ in flags) { f = ({ read(ys) })\ncontinue }
                val used = f()
            }";

#[test]
fn ordinary_continue_transports_actual_ys_pair_and_live_provider_to_header() {
    for (rooted, bad) in [(false, false), (true, false), (true, true)] {
        check_source(CONTINUED, rooted, bad, false);
    }
    let near = CONTINUED.replace("\ncontinue }", "\nread(ys)\ncontinue }");
    assert_ne!(near, CONTINUED);
    check_source(&near, true, false, true);
}

#[inline(never)]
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

    let jump = |wanted: &str| {
        let (id, node) = parsed
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| sources.slice(node.span()).ok() == Some(wanted))
            .unwrap();
        (UnitExpressionId::new(owner.source_unit(), id), node.span())
    };
    let (continued, span) = jump("continue");
    let candidate =
        check_compilation_unit_ownership(&sources, &inputs, &names, &env, &typed).unwrap();
    if other.is_some() || near {
        assert_rejected(candidate, source, item, other);
        return;
    }
    let receipt = candidate
        .direct_shared(typed.types(), owner.id(), item)
        .expect("actual named Continue");
    assert_eq!(
        receipt.continued_at(typed.types(), item, owner.id()),
        Some(continued)
    );
    assert!(candidate.requires_named_owned_body(item));
    let reader = index
        .declarations()
        .iter()
        .find(|decl| decl.name() == "read")
        .unwrap();
    assert_eq!(receipt.continued_at(typed.types(), item, reader.id()), None);
    let valid = candidate.validate().unwrap();
    let view =
        owned_compilation_unit_view(&sources, &inputs, &names, &env, &typed, &valid).unwrap();
    let (program, fun) =
        crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, owner.id()).unwrap();
    verify_program(&program).unwrap();
    let run = program.module(fun.module()).unwrap().function(fun).unwrap();
    check_pairs(run);
    let continuations = run
        .blocks
        .iter()
        .filter(|block| {
            block
                .terminator
                .as_ref()
                .is_some_and(|term| term.origin.span() == span)
        })
        .collect::<Vec<_>>();
    let [first, steady] = continuations.as_slice() else {
        panic!("real first and steady Continue");
    };
    let first_edge = goto(first);
    assert_eq!(first_edge.target, goto(steady).target);
    for block in [first, steady] {
        let ends = block
            .instructions
            .iter()
            .filter_map(|id| {
                let instruction = run.instruction(*id).unwrap();
                matches!(instruction.operation, Operation::BorrowEnd { .. }).then_some(instruction)
            })
            .collect::<Vec<_>>();
        let [end] = ends.as_slice() else {
            panic!("only the element ends on Continue");
        };
        assert_eq!(end.origin.span(), span);
        let Operation::BorrowEnd { loan } = end.operation else {
            unreachable!()
        };
        assert!(!goto(block).arguments.contains(&EntityId::Loan(loan)));
    }
}

#[inline(never)]
fn assert_rejected(
    raw: lang_frontend::ownership_checking::CompilationUnitOwnership,
    source: lang_frontend::source::SourceId,
    item: UnitItemId,
    other: Option<lang_frontend::source::SourceId>,
) {
    assert!(raw.diagnostics().iter().any(
        |diag| diag.code().to_string() == "L0164" && diag.primary_span().source_id() == source
    ));
    if let Some(other) = other {
        assert!(
            raw.diagnostics()
                .iter()
                .any(|diag| diag.code().to_string() == "L0133"
                    && diag.primary_span().source_id() == other)
        );
    }
    assert!(!raw.requires_named_owned_body(item));
    assert!(raw.drops().is_empty() && raw.loans().is_empty() && raw.iterations().is_empty());
    assert!(raw.validate().is_err());
}

#[test]
fn ordinary_continue_native_retires_selected_roots_in_order() {
    // Exercise only this newly enabled source: empty for the initial xs
    // role, and three real deliveries for explicit first/steady Continue.
    for (flags, first, last) in [
        ("listOf<Boolean>()", 22, 11),
        ("listOf(true, false, true)", 11, 22),
    ] {
        let text = format!(
            "{CONTINUED}\nfun drive(): Unit {{ val flags = {flags}; run(listOf(11), listOf(22), flags) }}"
        );
        eprintln!("explicit Continue native flags={flags}, root release {first} -> {last}");
        super::super::check_native_driver(&text, true, first, last);
    }
}
