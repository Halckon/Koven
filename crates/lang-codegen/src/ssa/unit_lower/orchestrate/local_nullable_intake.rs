//! Ordinary named lowering and exact legacy rejection in both Unit layouts.
use super::*;
#[cfg(target_os = "macos")]
mod native;
use crate::ssa::model::{Edge, EntityId, Operation, TerminatorKind};
use lang_frontend::{
    name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::check_compilation_unit_ownership,
    type_checking::{check_compilation_unit_types, standard_environments},
};

#[test]
fn ordinary_owned_nullable_recurrence_and_exact_borrowed_rejection() {
    const SOURCE: &str = r#"fun read(xs: List<Int>) { if (xs[0] == 1) { println("read-old") } }
fun run(flags: List<Boolean>) {
    var saved = if (false) (move {}) else null
    for (flag in flags) {
        val xs_local = listOf(1)
        val current: move () -> Unit = move { read(xs_local) }
        if (flag) { saved = current } else {
            val old = saved!!
            block { val used = old() }
            saved = current
        }
    }
}
fun main() {
    val empty = listOf<Boolean>()
    run(empty)
    println("zero returned")
    val flags = listOf(true, false)
    run(flags)
    println("two returned")
}"#;
    for rooted in [false, true] {
        original_rejected(rooted);
        for near in [
            SOURCE.replacen("if (false)", "if (true)", 1),
            SOURCE.replacen(
                "            saved = current
",
                "            saved = current
            saved = null
",
                1,
            ),
        ] {
            near_not_named(&near, rooted);
        }
        let mut sources = SourceMap::new();
        let id = sources.add_source("nullable-loop.ko", SOURCE).unwrap();
        let parsed = lang_frontend::parser::parse_file(
            &sources,
            &lang_frontend::lexer::lex(&sources, id).unwrap(),
        )
        .unwrap();
        let inputs = [if rooted {
            SourceUnitInput::new("root", "nullable-loop.ko", id, &parsed)
        } else {
            SourceUnitInput::memory_document(id, &parsed)
        }];
        let (env, environment) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let decl = |text| {
            names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|row| sources.slice(row.name_span()) == Ok(text))
                .unwrap()
        };
        let owner = decl("run");
        let main = decl("main");
        let reader = decl("read");
        let raw = check_compilation_unit_ownership(&sources, &inputs, &names, &environment, &typed)
            .unwrap();
        let valid = raw.validate().unwrap_or_else(|raw| {
            panic!(
                "ordinary checked Unit rooted={rooted}: {:?}; {:?}",
                raw.diagnostics(),
                raw.deferred()
            )
        });
        let owned = valid.ownership();
        let item = lang_frontend::type_checking::UnitItemId::new(owner.source_unit(), owner.root());
        assert!(owned.requires_named_owned_body(item));
        let receipt = owned.nullable_owned_loop(typed.types(), item).unwrap();
        assert_eq!(receipt.site().owner, owner.id());
        assert!(
            owned
                .nullable_owned_loop(
                    typed.types(),
                    lang_frontend::type_checking::UnitItemId::new(
                        reader.source_unit(),
                        reader.root()
                    )
                )
                .is_none()
        );
        let (program, roots) = lower_unit_roots_impl(
            (&sources, &inputs),
            &names,
            typed.types(),
            owned,
            None,
            (&[main.id()], false),
            None,
        )
        .unwrap_or_else(|err| panic!("real standard module rooted={rooted}: {err:?}"));
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let main_id = roots[&main.id()];
        let module = program.module(main_id.module()).unwrap();
        let actual_main = module.function(main_id).unwrap();
        let source_call = |function: &crate::ssa::model::Function, text| {
            let hits = function
                .instructions
                .iter()
                .filter_map(|row| match row.operation {
                    Operation::DirectCall { callee, .. }
                        if sources.slice(row.origin.span()) == Ok(text) =>
                    {
                        Some(callee)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            let [callee] = hits.as_slice() else {
                panic!("one actual checked call: {text}");
            };
            *callee
        };
        let run_id = source_call(actual_main, "run(flags)");
        assert_eq!(source_call(actual_main, "run(empty)"), run_id);
        assert_ne!(run_id, main_id);
        let run = module.function(run_id).unwrap();
        let one = |predicate: &dyn Fn(&Operation) -> bool| {
            let mut found = run
                .instructions
                .iter()
                .filter(|inst| predicate(&inst.operation));
            let op = found.next().unwrap();
            assert!(found.next().is_none());
            op
        };
        let formed = one(&|op| matches!(op, Operation::ClosureConstruct { .. }));
        let Operation::ClosureConstruct { thunk, .. } = formed.operation else {
            unreachable!()
        };
        let reader_id = source_call(module.function(thunk).unwrap(), "read(xs_local)");
        assert_ne!(reader_id, main_id);
        assert_ne!(reader_id, run_id);
        assert!(module.function(reader_id).is_some());
        let null = one(&|op| matches!(op, Operation::NullableNull { .. }));
        let fresh = one(&|op| matches!(op, Operation::NullableWrap { .. }));
        let packed = one(&|op| matches!(op, Operation::AggregateConstruct { .. }));
        assert!(matches!(&packed.operation,
            Operation::AggregateConstruct { fields, .. } if [EntityId::Value(fields[0])] == formed.results.as_slice()));
        assert!(matches!(fresh.operation,
            Operation::NullableWrap { owner, .. } if [EntityId::Value(owner)] == packed.results.as_slice()));

        let edges = |term: &TerminatorKind| -> Vec<Edge> {
            match term {
                TerminatorKind::Branch(e) => vec![e.clone()],
                TerminatorKind::Conditional {
                    when_true,
                    when_false,
                    ..
                } => vec![when_true.clone(), when_false.clone()],
                TerminatorKind::NullableBranch {
                    when_null,
                    when_non_null,
                    ..
                } => vec![when_null.clone(), when_non_null.clone()],
                _ => vec![],
            }
        };
        let all_edges = run
            .blocks
            .iter()
            .flat_map(|b| edges(&b.terminator.as_ref().unwrap().kind))
            .collect::<Vec<_>>();
        let compare = one(&|op| matches!(op, Operation::Compare { .. }));
        let header = run.block(compare.block).unwrap();
        let incoming = all_edges
            .iter()
            .filter(|e| e.target == header.id)
            .collect::<Vec<_>>();
        assert_eq!(incoming.len(), 2);
        let lineage = |entity, anchor| {
            let mut pending = vec![entity];
            let mut seen = Vec::new();
            while let Some(id) = pending.pop() {
                if id == anchor {
                    return true;
                }
                if seen.contains(&id) {
                    continue;
                }
                seen.push(id);
                for block in &run.blocks {
                    if let Some(column) = block.parameters.iter().position(|actual| *actual == id) {
                        pending.extend(all_edges.iter().filter_map(|e| {
                            (e.target == block.id)
                                .then(|| e.arguments.get(column).copied())
                                .flatten()
                        }));
                    }
                }
            }
            false
        };
        let seeds = &null.results[0];
        let next = &fresh.results[0];
        let mut paired = (0..header.parameters.len()).filter_map(|column| {
            let args = [incoming[0].arguments[column], incoming[1].arguments[column]];
            ((lineage(args[0], *seeds)
                && lineage(args[1], *next)
                && !lineage(args[1], *seeds)
                && !lineage(args[0], *next))
                || (lineage(args[1], *seeds)
                    && lineage(args[0], *next)
                    && !lineage(args[0], *seeds)
                    && !lineage(args[1], *next)))
            .then_some(header.parameters[column])
        });
        let saved = paired
            .next()
            .expect("sole old header parameter, null seed and fresh-only backedge");
        assert!(paired.next().is_none());

        let (old, view, present) = run
            .blocks
            .iter()
            .find_map(|block| match &block.terminator.as_ref()?.kind {
                TerminatorKind::NullableBranch {
                    owner,
                    view,
                    when_non_null,
                    ..
                } => Some((EntityId::Value(*owner), *view, when_non_null)),
                _ => None,
            })
            .unwrap();
        assert!(lineage(old, saved));
        let col = present.arguments.iter().position(|id| *id == old).unwrap();
        let dest = run.block(present.target).unwrap();
        assert_eq!(dest.parameters.last(), Some(&EntityId::Loan(view)));
        let take = one(&|op| matches!(op, Operation::NullableTake { .. }));
        assert_eq!(take.block, dest.id);
        assert!(
            matches!(take.operation, Operation::NullableTake { owner, proof }
            if EntityId::Value(owner) == dest.parameters[col] && proof == view)
        );
        let expl = one(&|op| matches!(op, Operation::AggregateExplode { .. }));
        assert!(
            matches!(expl.operation, Operation::AggregateExplode { aggregate }
            if [EntityId::Value(aggregate)] == take.results.as_slice())
        );
        let invoke = one(&|op| matches!(op, Operation::CallableInvoke { .. }));
        assert!(
            matches!(invoke.operation, Operation::CallableInvoke { callable, .. }
            if [EntityId::Value(callable)] == expl.results.as_slice())
        );
        let drops = run.instructions.iter().filter(|row|
            matches!(row.operation, Operation::Drop { owner } if [EntityId::Value(owner)] == expl.results.as_slice())
        ).collect::<Vec<_>>();
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].block, invoke.block);
        let ops = &run.block(invoke.block).unwrap().instructions;
        assert!(
            ops.iter().position(|id| *id == invoke.id).unwrap()
                < ops.iter().position(|id| *id == drops[0].id).unwrap()
        );

        let TerminatorKind::Conditional { when_false, .. } =
            &header.terminator.as_ref().unwrap().kind
        else {
            panic!("real provider guard");
        };
        let terminal = run.block(when_false.target).unwrap();
        let terminal_ops = terminal
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        assert!(matches!(terminal_ops.as_slice(),
            [ended, holder] if matches!(ended.operation, Operation::BorrowEnd { .. })
                && matches!(holder.operation, Operation::Drop { owner } if lineage(EntityId::Value(owner), saved))));
        assert_eq!(
            run.instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::Drop { owner }
            if lineage(EntityId::Value(owner), saved)))
                .count(),
            2
        );
        #[cfg(target_os = "macos")]
        native::check(&program, main_id, run_id, reader_id, rooted);
    }
}

// Exact original legacy source; the ordinary Unit must still reject its
// borrowed callable view capture. The lawful sibling is not the same program.
fn original_rejected(rooted: bool) {
    const ORIGINAL: &str = r#"fun read(xs: List<Int>) {}
fun <T> none(): T? { return null }
fun run(flags: List<Boolean>, xs: List<Int>, ys: List<Int>) {
    var saved = none<move () -> Unit>()
    for (flag in flags) {
        val chosen: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })
        val current: move () -> Unit = move {
            val inner: move () -> Unit = move { val used = chosen() }
            val used = inner()
        }
        if (flag) { saved = current } else {
            val old = saved!!
            block { val used = old() }
            saved = current
        }
    }
}"#;
    assert_eq!(ORIGINAL.len(), 584);
    let mut sources = SourceMap::new();
    let id = sources.add_source("legacy-nullable.ko", ORIGINAL).unwrap();
    let parsed = lang_frontend::parser::parse_file(
        &sources,
        &lang_frontend::lexer::lex(&sources, id).unwrap(),
    )
    .unwrap();
    let inputs = [if rooted {
        SourceUnitInput::new("root", "legacy-nullable.ko", id, &parsed)
    } else {
        SourceUnitInput::memory_document(id, &parsed)
    }];
    let (env, environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &environment, &typed).unwrap();
    let [diagnostic] = owned.diagnostics() else {
        panic!("exact legacy diagnostics: {:?}", owned.diagnostics());
    };
    assert_eq!(diagnostic.code().to_string(), "L0138");
    assert_eq!(sources.slice(diagnostic.primary_span()), Ok("chosen"));
    assert_eq!(
        (
            diagnostic.primary_span().start(),
            diagnostic.primary_span().end()
        ),
        (373, 379)
    );
    assert!(owned.validate().is_err());
}

fn near_not_named(text: &str, rooted: bool) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("nullable-near.ko", text).unwrap();
    let parsed = lang_frontend::parser::parse_file(
        &sources,
        &lang_frontend::lexer::lex(&sources, source).unwrap(),
    )
    .unwrap();
    let inputs = [if rooted {
        SourceUnitInput::new("root", "nullable-near.ko", source, &parsed)
    } else {
        SourceUnitInput::memory_document(source, &parsed)
    }];
    let (env, environment) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let owner = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|row| sources.slice(row.name_span()) == Ok("run"))
        .unwrap();
    let item = lang_frontend::type_checking::UnitItemId::new(owner.source_unit(), owner.root());
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &environment, &typed).unwrap();
    assert!(owned.nullable_owned_loop(typed.types(), item).is_none());
    assert!(!owned.requires_named_owned_body(item));
}
