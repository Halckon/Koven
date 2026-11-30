//! Ordinary exact Break: actual terminal, no backedge or continuing provider.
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

const BROKEN: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) {
                var f: () -> Unit = { read(xs) }
                for (_ in flags) { f = ({ read(ys) })\nbreak }
                val used = f()
            }";

#[test]
fn ordinary_break_transports_actual_ys_pair_only_to_terminal() {
    for (rooted, bad) in [(false, false), (true, false), (true, true)] {
        check_source(BROKEN, rooted, bad, false);
    }
    let near = BROKEN.replace("\nbreak }", "\nread(ys)\nbreak }");
    assert_ne!(near, BROKEN);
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
    let (broken, span) = jump("break");
    let candidate =
        check_compilation_unit_ownership(&sources, &inputs, &names, &env, &typed).unwrap();
    if other.is_some() || near {
        assert_rejected(candidate, source, item, other);
        return;
    }
    let receipt = candidate
        .direct_shared(typed.types(), owner.id(), item)
        .expect("actual named Break");
    assert_eq!(
        receipt
            .break_actions(typed.types(), item, owner.id())
            .unwrap()
            .0,
        broken
    );
    assert!(candidate.requires_named_owned_body(item));
    let wrong_owner = index
        .declarations()
        .iter()
        .find(|decl| decl.name() == "read")
        .unwrap();
    assert!(
        receipt
            .break_actions(typed.types(), item, wrong_owner.id())
            .is_none()
    );
    let valid = candidate.validate().unwrap();
    let view =
        owned_compilation_unit_view(&sources, &inputs, &names, &env, &typed, &valid).unwrap();
    let (program, fun) =
        crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, owner.id()).unwrap();
    verify_program(&program).unwrap();
    let run = program.module(fun.module()).unwrap().function(fun).unwrap();
    check_break(run, span);
}

fn check_break(run: &Function, span: lang_frontend::source::Span) {
    let entry = run.block(run.entry_block().unwrap()).unwrap();
    let [xs, ys, EntityId::Loan(flags)] = entry.parameters.as_slice() else {
        panic!("actual roots and provider");
    };
    let formed = run
        .instructions
        .iter()
        .filter_map(formed)
        .collect::<Vec<_>>();
    let [(initial, old, old_child, _), (new, holder, child, _)] = formed.as_slice() else {
        panic!("exactly initial and first replacement; no steady formation");
    };
    assert_eq!(initial.block, entry.id);
    assert_eq!(capture_root(run, *old_child), *xs);
    let protector = run
        .instructions
        .iter()
        .find_map(|op| {
            matches!(op.operation, Operation::SharedReborrow { source } if source == *flags)
                .then(|| op.results[0])
        })
        .unwrap();
    let entry_edge = goto(entry);
    let header = run.block(entry_edge.target).unwrap();
    let (taken, empty) = branch(header);
    assert_eq!(taken.target, new.block);
    assert_eq!(
        capture_root(run, *child),
        map(run, taken, map(run, entry_edge, *ys))
    );
    let provider_at_header = map(run, entry_edge, protector);
    let actual_provider = map(run, taken, provider_at_header);
    let x = map(run, empty, map(run, entry_edge, *old));
    check_terminal(run, empty, x, map(run, empty, provider_at_header));
    let predecessor = run.block(new.block).unwrap();
    let edge = goto(predecessor);
    assert_eq!(predecessor.terminator.as_ref().unwrap().origin.span(), span);
    assert_ne!(edge.target, header.id);
    let ops = predecessor
        .instructions
        .iter()
        .map(|id| run.instruction(*id).unwrap())
        .collect::<Vec<_>>();
    let ends = ops
        .iter()
        .filter_map(|op| match op.operation {
            Operation::BorrowEnd { loan } => {
                assert_eq!(op.origin.span(), span);
                Some(EntityId::Loan(loan))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [element, provider] = ends.as_slice() else {
        panic!("actual element and provider End on Break");
    };
    assert_eq!(*provider, actual_provider);
    assert_ne!(*element, *child);
    assert!(!edge.arguments.contains(element) && !edge.arguments.contains(provider));
    let begin = ops
        .iter()
        .find(|op| op.results.contains(element))
        .expect("actual delivery child");
    assert!(matches!(begin.operation, Operation::BorrowBegin { .. }));
    let terminal = run.block(edge.target).unwrap();
    assert!(matches!(
        terminal.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return { .. }
    ));
    let terminal_ops = terminal
        .instructions
        .iter()
        .map(|id| &run.instruction(*id).unwrap().operation)
        .collect::<Vec<_>>();
    let [
        Operation::CallableInvoke { callable, .. },
        Operation::Drop { owner: selected },
        Operation::Drop { owner: root },
    ] = terminal_ops.as_slice()
    else {
        panic!("no guard, element acquisition or extra provider end after Break");
    };
    assert_eq!(map(run, edge, *holder), EntityId::Value(*callable));
    assert_eq!(callable, selected);
    assert!(matches!(map(run, edge, *child), EntityId::Loan(_)));
    assert_eq!(
        map(run, edge, capture_root(run, *child)),
        EntityId::Value(*root)
    );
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
fn ordinary_break_native_retires_selected_roots_in_order() {
    // The nonempty provider could deliver further elements but this exact
    // witness takes the first Break. Native fate is checked by real frees;
    // SSA separately requires that no next acquisition/recurrence exists.
    for (flags, first, last) in [
        ("listOf<Boolean>()", 22, 11),
        ("listOf(true, false, true)", 11, 22),
    ] {
        let text = format!(
            "{BROKEN}\nfun drive(): Unit {{ val flags = {flags}; run(listOf(11), listOf(22), flags) }}"
        );
        eprintln!("explicit Break native flags={flags}, root release {first} -> {last}");
        super::super::check_native_driver(&text, true, first, last);
    }
}

#[test]
fn compound_original_fallthrough_carries_the_selected_pair_into_the_actual_header() {
    // Empty transfer in exactly the retained compound witness's formatting.
    let source = BROKEN.replace("\nbreak }", "\n }");
    assert_eq!(source.len(), 247);
    for rooted in [false, true] {
        let unit = super::super::analyze(&source, rooted).unwrap();
        let (program, function) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        verify_program(&program).unwrap();
        let run = program
            .module(function.module())
            .unwrap()
            .function(function)
            .unwrap();
        check_pairs(run);
    }
}
