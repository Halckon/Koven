//! Exact ordinary List iteration with fresh, independent, lexical String borrowing.
use crate::ssa::{
    model::{
        BlockId, ComparisonOperator, Edge, EntityId, Function, LoanKind, Operation, TerminatorKind,
    },
    unit_lower::lower_owned_unit_with_entry,
    unit_lower_test_support::parsed,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        UnitPreflightFacts, check_compilation_unit_ownership, owned_compilation_unit_view,
    },
    parser::Statement,
    source::SourceMap,
    type_checking::{UnitStatementId, check_compilation_unit_types, standard_environments},
};
use std::collections::BTreeSet;

#[test]
fn ordinary_fresh_list_preserves_provider_across_real_body_retirement() {
    const PROVIDER: &str = "fun view(source: String): borrow String from source = source";
    const APP: &str = r#"
fun sink(own text: String): Unit {}
fun scan(items: List<Int>): Unit {
    val text = "kept".clone()
    for (_ in items) { borrow val local = view(text); println(local) }
    sink(text)
}
fun entry(): Unit {
    scan(listOf<Int>())
    println("zero done")
    scan(listOf(1, 2))
}
"#;
    let (names_env, env) = standard_environments();
    for (rooted, terminator, foreign) in [
        (false, "", false),
        (true, "", false),
        (false, "; break", false),
        (false, "; continue", false),
        (false, "; return", false),
        (true, "", true),
    ] {
        let mut sources = SourceMap::new();
        let app_text = APP.replace(
            "println(local) }",
            &format!("println(local){terminator} }}"),
        );
        let text = if rooted {
            format!("package q\nimport p.view\n{app_text}")
        } else {
            format!("{PROVIDER}\n{app_text}")
        };
        let (source, app) = parsed(&mut sources, "q/app.ko", &text);
        let (lib_source, library) =
            parsed(&mut sources, "p/view.ko", &format!("package p\n{PROVIDER}"));
        let (foreign_source, invalid) = parsed(
            &mut sources,
            "r/invalid.ko",
            r#"package r
fun consume(own value: String): Unit {}
fun invalid(): Unit { val value = "foreign".clone(); consume(value); println(value) }"#,
        );
        let mut inputs = if rooted {
            vec![
                SourceUnitInput::new("root", "p/view.ko", lib_source, &library),
                SourceUnitInput::new("root", "q/app.ko", source, &app),
            ]
        } else {
            vec![SourceUnitInput::memory_document(source, &app)]
        };
        if foreign {
            inputs.push(SourceUnitInput::new(
                "root",
                "r/invalid.ko",
                foreign_source,
                &invalid,
            ));
        }
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
            .unwrap()
            .validate()
            .unwrap();
        let types = || {
            check_compilation_unit_types(&sources, &inputs, &names, &env)
                .unwrap()
                .validate()
                .unwrap()
        };
        let typed = types();
        let declaration = |name| {
            names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.name() == name)
                .unwrap()
        };
        let scan = declaration("scan");
        let entry = declaration("entry");
        let sink = declaration("sink");
        let provider = declaration("view");
        let selected = app
            .ast()
            .statements()
            .iter()
            .find_map(|(id, node)| {
                matches!(node.payload(), Statement::For { .. })
                    .then_some(UnitStatementId::new(scan.source_unit(), id))
            })
            .unwrap();
        let ordinary =
            check_compilation_unit_ownership(&sources, &inputs, &names, &env, &typed).unwrap();
        if foreign {
            assert!(
                ordinary
                    .diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0131"
                        && d.primary_span().source_id() == foreign_source),
                "{:?}",
                ordinary.diagnostics()
            );
            assert!(ordinary.fresh_list_body_borrows().is_empty());
            assert!(ordinary.validate().is_err());
            continue;
        }
        if !terminator.is_empty() {
            // Guide v0.95 (SPEC-1021 R-loop) permits loop-body borrow locals with early loop exits,
            // while keeping the bounded fresh-list lowering fast path closed for these shapes.
            assert!(
                ordinary.diagnostics().is_empty(),
                "{:?}",
                ordinary.diagnostics()
            );
            assert!(ordinary.fresh_list_body_borrows().is_empty());
            assert!(ordinary.validate().is_ok());
            continue;
        }
        let ordinary = ordinary
            .validate()
            .unwrap_or_else(|bad| panic!("{:?}", bad.diagnostics()));
        assert!(
            ordinary
                .ownership()
                .fresh_list_body_borrows()
                .values()
                .any(|plan| plan.descriptor().statement() == selected)
        );
        let product =
            owned_compilation_unit_view(&sources, &inputs, &names, &env, &typed, &ordinary)
                .unwrap();
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
            lower_owned_unit_with_entry(&product, entry.id())
        });
        let (program, main) = lowered.expect("actual ordinary Unit lowering");
        verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, main).unwrap();
        let module = program.module(main.module()).unwrap();
        let scan_span = app.ast().items().get(scan.root()).unwrap().span();
        let scan = module
            .functions
            .iter()
            .find(|f| f.origin.span() == scan_span)
            .unwrap();
        assert!(
            routes.contains(&scan.name),
            "the actual scan body takes Refine: {routes:?}"
        );
        let sink_span = app.ast().items().get(sink.root()).unwrap().span();
        let provider_span = (if rooted { &library } else { &app })
            .ast()
            .items()
            .get(provider.root())
            .unwrap()
            .span();
        assert_physical_loop(
            &sources,
            scan,
            |id| module.function(id).unwrap().origin.span(),
            sink_span,
            provider_span,
            None,
        );
        if rooted {
            use crate::native_tests::boxed_enum_tests::{
                assert_success, run_counted_allocations_in_order,
            };
            // The empty List uses the sentinel; scan still frees its String.
            // The second call frees its own String before its caller's nonempty List.
            assert_success(
                &run_counted_allocations_in_order(&llvm, &[0, 2, 1]),
                b"zero done\nkept\nkept\n",
            );
        }
    }
}

fn assert_physical_loop(
    sources: &SourceMap,
    scan: &Function,
    declaration_span: impl Fn(crate::ssa::model::FunctionId) -> lang_frontend::source::Span,
    sink_span: lang_frontend::source::Span,
    provider_span: lang_frontend::source::Span,
    guard_breaks: Option<bool>,
) {
    let guarded = guard_breaks.is_some();
    let guard_breaks = guard_breaks == Some(true);
    use crate::ssa::model::{EntityType, PlaceAccess};
    use EntityId::{Loan, Place, Value};
    let entry = scan.entry_block().unwrap();
    let [inherited @ Loan(inherited_id), rest @ ..] =
        scan.block(entry).unwrap().parameters.as_slice()
    else {
        panic!("actual inherited List loan");
    };
    let flag = match (guarded, rest) {
        (false, []) => None,
        (true, [flag @ Loan(_)]) => Some(*flag),
        _ => panic!("exact entry guard is a borrowed Boolean: {rest:?}"),
    };
    let unique = |label, predicate: &dyn Fn(&crate::ssa::model::Instruction) -> bool| {
        let selected = scan
            .instructions
            .iter()
            .filter(|row| predicate(row))
            .collect::<Vec<_>>();
        assert_eq!(
            selected.len(),
            1,
            "{label}: selected physical rows {:?}",
            selected
                .iter()
                .map(|row| (
                    row.id,
                    row.block,
                    &row.operation,
                    row.origin.span(),
                    sources.slice(row.origin.span())
                ))
                .collect::<Vec<_>>(),
        );
        selected[0]
    };
    let definition = |label, entity| unique(label, &|row| row.results.contains(&entity));
    let single_origin = |label, entity| {
        let roots = origins(scan, entity);
        assert_eq!(
            roots.len(),
            1,
            "{label}: {entity:?} physical origins {roots:?}"
        );
        *roots.first().unwrap()
    };
    let call = unique("checked String borrow call", &|row| {
        sources.slice(row.origin.span()) == Ok("view(text)")
            && matches!(row.operation, Operation::BorrowCall { callee, .. } if declaration_span(callee) == provider_span)
    });
    let Operation::BorrowCall {
        source: root,
        ref arguments,
        ..
    } = call.operation
    else {
        unreachable!()
    };
    assert_eq!(arguments.as_slice(), [Loan(root)]);
    let [result @ Loan(_)] = call.results.as_slice() else {
        panic!("actual returned String loan");
    };
    let actual_root = single_origin("String backing loan", Loan(root));
    let borrow = definition("String backing loan definition", actual_root);
    let Operation::BorrowBegin {
        place: string_place,
        kind: LoanKind::Shared,
    } = borrow.operation
    else {
        panic!("Call's actual backing definition is {:?}", borrow.operation);
    };
    let root_def = definition(
        "String backing place definition",
        single_origin("String backing place", Place(string_place)),
    );
    let Operation::RootPlace { owner: string } = root_def.operation else {
        panic!("Call's actual backing place is {:?}", root_def.operation);
    };
    let owner_entity = single_origin("original String owner", Value(string));
    let owner = definition("original String owner definition", owner_entity);
    assert!(matches!(owner.operation, Operation::StringClone { .. }));
    assert_eq!(sources.slice(owner.origin.span()), Ok("\"kept\".clone()"));

    let print = unique("selected String observation", &|row| {
        sources.slice(row.origin.span()) == Ok("println(local)")
            && matches!(row.operation, Operation::PrintString { .. })
    });
    let Operation::PrintString { value: mut printed } = print.operation else {
        unreachable!()
    };
    let mut seen_print = BTreeSet::new();
    while single_origin("observed Shared String", Loan(printed)) != *result {
        let current = single_origin("observed Shared String forwarding", Loan(printed));
        assert!(seen_print.insert(current));
        let instruction = definition("observation source definition", current);
        let Operation::SharedReborrow { source } = instruction.operation else {
            panic!("observation cannot substitute {:?}", instruction.operation);
        };
        printed = source;
    }
    let sink = unique("checked owning sink", &|row| {
        sources.slice(row.origin.span()) == Ok("sink(text)")
            && matches!(row.operation, Operation::DirectCall { callee, .. } if declaration_span(callee) == sink_span)
    });
    let Operation::DirectCall {
        receiver: None,
        ref arguments,
        ..
    } = sink.operation
    else {
        unreachable!()
    };
    let [arg @ Value(_)] = arguments.as_slice() else {
        panic!("owning sink argument");
    };
    assert_eq!(
        single_origin("actual owning sink operand", *arg),
        owner_entity
    );
    if guard_breaks {
        assert!(scan.instructions.iter().all(|row| !matches!(row.operation,
            Operation::Drop { owner } if origins(scan, Value(owner)) == BTreeSet::from([owner_entity])
        )), "the original String only moves into the verified tail sink");
    }

    let elem_place = unique("element place on checked loop", &|row| {
        matches!(row.operation, Operation::ContainerElementPlace { .. })
            && sources
                .slice(row.origin.span())
                .is_ok_and(|text| text.starts_with("for (_ in items)"))
    });
    let Operation::ContainerElementPlace {
        owner: provider_operand,
        index,
    } = elem_place.operation
    else {
        unreachable!()
    };
    let provider_entity = single_origin("actual List iteration lease", provider_operand);
    let acquire = definition("List provider loan definition", provider_entity);
    assert!(
        matches!(acquire.operation, Operation::SharedReborrow { source } if source == *inherited_id)
    );
    let provider = &provider_entity;
    let [Place(element_place)] = elem_place.results.as_slice() else {
        panic!("real element place");
    };
    let element = unique("borrow of checked element place", &|row| {
        matches!(row.operation,
        Operation::BorrowBegin { place, kind: LoanKind::Shared } if place == *element_place)
    });
    let [element @ Loan(_)] = element.results.as_slice() else {
        panic!("actual element loan");
    };

    let guard = unique("actual loop header comparison", &|row| {
        let Operation::Compare {
            operator: ComparisonOperator::LessThan,
            left: cursor,
            right: bound,
        } = row.operation
        else {
            return false;
        };
        if origins(scan, Value(index)) != origins(scan, Value(cursor)) {
            return false;
        }
        let Some(TerminatorKind::Conditional { condition, .. }) = scan
            .block(row.block)
            .and_then(|block| block.terminator.as_ref())
            .map(|term| &term.kind)
        else {
            return false;
        };
        let bounds = origins(scan, Value(bound));
        row.results.as_slice() == [Value(*condition)]
            && scan.instructions.iter().any(|candidate| {
                matches!(candidate.operation, Operation::ContainerLength { owner }
                    if origins(scan, owner) == BTreeSet::from([*provider]))
                    && candidate.results.len() == 1
                    && bounds == BTreeSet::from([candidate.results[0]])
            })
    });
    let header = scan.block(guard.block).unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &header.terminator.as_ref().unwrap().kind
    else {
        unreachable!()
    };
    let bodies = if let Some(flag) = flag {
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        } = scan.entity(flag).unwrap().ty
        else {
            panic!("declared borrowed Boolean has an inherited Shared loan");
        };
        let read = unique("actual read of the exact borrowed Boolean formal", &|row| {
            matches!(row.operation, Operation::Read { source: PlaceAccess::Loan(loan) }
                if origins(scan, Loan(loan)) == BTreeSet::from([flag]))
                && sources.slice(row.origin.span()) == Ok("skip")
        });
        let [condition_value @ Value(_)] = read.results.as_slice() else {
            panic!("Borrow Boolean read must produce an actual copied value");
        };
        assert_eq!(
            scan.entity(*condition_value).unwrap().ty,
            EntityType::Value(target)
        );
        let [guard_block] = scan
            .blocks
            .iter()
            .filter(|block| {
                matches!(&block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Conditional { condition, .. }
                    if origins(scan, Value(*condition)) == BTreeSet::from([*condition_value]))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("exact independent Boolean split");
        };
        let TerminatorKind::Conditional {
            when_true: take,
            when_false: fallthrough,
            ..
        } = &guard_block.terminator.as_ref().unwrap().kind
        else {
            unreachable!()
        };
        let mut prefix = linear(scan, when_true.target, Some(guard_block.id));
        prefix.push(guard_block.id);
        let lanes = [take, fallthrough]
            .into_iter()
            .enumerate()
            .map(|(index, arm)| {
                let mut path = prefix.clone();
                path.extend(linear(
                    scan,
                    arm.target,
                    (!(guard_breaks && index == 0)).then_some(header.id),
                ));
                path
            })
            .collect::<Vec<_>>();
        assert_ne!(
            lanes[0].last(),
            lanes[1].last(),
            "distinct real cleanup edges"
        );
        lanes.into_iter().collect::<Vec<_>>()
    } else {
        vec![linear(scan, when_true.target, Some(header.id))]
    };
    let exhausted = linear(scan, when_false.target, None);
    let ids = |lane: &[BlockId]| {
        lane.iter()
            .flat_map(|&id| scan.block(id).unwrap().instructions.iter().copied())
            .collect::<Vec<_>>()
    };
    let exit_ids = ids(&exhausted);
    let ends = |ids: &[crate::ssa::model::InstructionId], target| {
        ids.iter()
            .copied()
            .filter(|&id| {
                matches!(scan.instruction(id).unwrap().operation, Operation::BorrowEnd { loan }
           if origins(scan, Loan(loan)) == BTreeSet::from([target]))
            })
            .collect::<Vec<_>>()
    };
    let [provider_end] = ends(&exit_ids, *provider)[..] else {
        panic!("one true exhaustion provider End");
    };
    assert!(
        exit_ids.iter().position(|&id| id == provider_end).unwrap()
            < exit_ids.iter().position(|&id| id == sink.id).unwrap()
    );
    let all = scan
        .instructions
        .iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    assert!(ends(&all, *inherited).is_empty());
    if let Some(flag) = flag {
        assert!(ends(&all, flag).is_empty());
    }
    let into_body = edge_to(scan, header.id, when_true.target);
    let carried = |edge: &Edge| {
        edge.arguments
            .iter()
            .any(|&arg| origins(scan, arg) == BTreeSet::from([*provider]))
    };
    // If liveness gives the provider a transport parameter, both
    // actual incoming lane and true delivery must trace to its one original.
    // Otherwise verify_program proved direct dominance and live ownership.
    let mut retired_by_lane = Vec::new();
    for (lane, body) in bodies.into_iter().enumerate() {
        let body_ids = ids(&body);
        let at = |id| body_ids.iter().position(|&row| row == id).unwrap();
        let [result_end] = ends(&body_ids, *result)[..] else {
            panic!("one per-iteration result End");
        };
        let [root_end] = ends(&body_ids, actual_root)[..] else {
            panic!("one per-iteration root End");
        };
        let [element_end] = ends(&body_ids, *element)[..] else {
            panic!("one real element End");
        };
        assert!(at(elem_place.id) < at(call.id) && at(call.id) < at(print.id));
        assert!(
            at(print.id) < at(result_end)
                && at(result_end) < at(root_end)
                && at(root_end) < at(element_end)
        );
        let exits_loop = guard_breaks && lane == 0;
        if exits_loop {
            let [break_provider_end] = ends(&body_ids, *provider)[..] else {
                panic!("one provider End on the actual Break");
            };
            assert_ne!(break_provider_end, provider_end);
            assert!(
                at(element_end) < at(break_provider_end) && at(break_provider_end) < at(sink.id)
            );
            assert!(
                !body.contains(&header.id),
                "true Break cannot revisit the header"
            );
        } else {
            assert!(ends(&body_ids, *provider).is_empty());
        }
        for id in [
            elem_place.id,
            element_end,
            borrow.id,
            call.id,
            print.id,
            result_end,
            root_end,
        ] {
            assert!(!exit_ids.contains(&id), "zero path has no per-body custody");
        }

        retired_by_lane.push([result_end, root_end, element_end]);
        assert!(!body.contains(&acquire.block) && !exhausted.contains(&acquire.block));
        if !exits_loop {
            let backedge = edge_to(scan, *body.last().unwrap(), header.id);
            if header
                .parameters
                .iter()
                .any(|&arg| origins(scan, arg) == BTreeSet::from([*provider]))
            {
                assert!(carried(backedge));
            }
        }
    }
    if guarded {
        let [true_cut, false_cut] = retired_by_lane.as_slice() else {
            unreachable!()
        };
        assert!(
            true_cut
                .iter()
                .zip(false_cut)
                .all(|(left, right)| left != right)
        );
    }
    if scan
        .block(when_true.target)
        .unwrap()
        .parameters
        .iter()
        .any(|&arg| origins(scan, arg) == BTreeSet::from([*provider]))
    {
        assert!(carried(into_body));
    }
}

fn edges(term: &TerminatorKind) -> Vec<&Edge> {
    match term {
        TerminatorKind::Branch(edge) => vec![edge],
        TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } => vec![when_true, when_false],
        _ => vec![],
    }
}

fn edge_to(function: &Function, from: BlockId, to: BlockId) -> &Edge {
    edges(
        &function
            .block(from)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind,
    )
    .into_iter()
    .find(|edge| edge.target == to)
    .unwrap()
}

pub(super) fn linear(
    function: &Function,
    mut from: BlockId,
    stop: Option<BlockId>,
) -> Vec<BlockId> {
    let mut path = vec![];
    while Some(from) != stop {
        assert!(!path.contains(&from));
        path.push(from);
        match &function
            .block(from)
            .unwrap()
            .terminator
            .as_ref()
            .unwrap()
            .kind
        {
            TerminatorKind::Branch(edge) => from = edge.target,
            TerminatorKind::Return { .. } if stop.is_none() => break,
            other => panic!("unexpected control in exact lane: {other:?}"),
        }
    }
    path
}

pub(super) fn origins(function: &Function, entity: EntityId) -> BTreeSet<EntityId> {
    let mut origins = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut pending = vec![entity];
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some((block, slot)) = function.blocks.iter().find_map(|block| {
            block
                .parameters
                .iter()
                .position(|&param| param == id)
                .map(|slot| (block, slot))
        }) && Some(block.id) != function.entry_block()
        {
            for source in &function.blocks {
                for edge in edges(&source.terminator.as_ref().unwrap().kind) {
                    if edge.target == block.id {
                        pending.push(edge.arguments[slot]);
                    }
                }
            }
        } else {
            origins.insert(id);
        }
    }
    origins
}

#[test]
fn ordinary_guarded_fresh_list_continue_retires_each_real_backedge() {
    exercise_guarded_fresh_list(false);
}

#[test]
fn ordinary_guarded_fresh_list_break_retires_true_provider_only() {
    exercise_guarded_fresh_list(true);
}

fn exercise_guarded_fresh_list(breaks: bool) {
    use lang_frontend::{
        ownership_checking::{
            UnitDropPoint as Point, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit, UnitIterationSourceAccess,
        },
        parser::Expression,
        type_checking::UnitExpressionId,
    };
    const PROVIDER: &str = "fun view(source: String): borrow String from source = source";
    const APP: &str = r#"
fun sink(own text: String): Unit {}
fun scan(items: List<Int>, skip: Boolean): Unit {
    val text = "kept".clone()
    for (_ in items) { borrow val local = view(text); EARLY println(local); if (skip) { JUMP } }
    sink(text)
}
fun entry(): Unit { scan(listOf<Int>(), false); scan(listOf(1, 2), true) }
"#;
    const ENTRY: &str =
        "fun entry(): Unit { scan(listOf<Int>(), false); scan(listOf(1, 2), true) }";
    const NATIVE_ENTRY: &str = r#"
fun entry(): Unit {
    println("zero false")
    scan(listOf<Int>(), false)
    println("zero true")
    scan(listOf<Int>(), true)
    val rounds = listOf(11, 22)
    println("two true")
    scan(rounds, true)
    if (rounds[0] == 11) { println("caller first intact") }
    println("two false")
    scan(rounds, false)
    if (rounds[1] == 22) { println("caller second intact") }
}
"#;
    let (names_env, env) = standard_environments();
    let expected_jump = if breaks { "break" } else { "continue" };
    for (rooted, early, jump, foreign) in [
        (false, "", expected_jump, false),
        (true, "", expected_jump, false),
        (false, "", "if (skip) { break }", false),
        (false, "sink(text); ", expected_jump, false),
        (true, "", expected_jump, true),
    ] {
        let mut sources = SourceMap::new();
        let native = rooted && early.is_empty() && jump == expected_jump && !foreign;
        let app_text = APP.replace("EARLY", early).replace("JUMP", jump);
        let app_text = if native {
            app_text.replace(ENTRY, NATIVE_ENTRY)
        } else {
            app_text
        };
        let text = if rooted {
            format!("package q\nimport p.view\n{app_text}")
        } else {
            format!("{PROVIDER}\n{app_text}")
        };
        let (source, app) = parsed(&mut sources, "q/app.ko", &text);
        let (provider, library) =
            parsed(&mut sources, "p/view.ko", &format!("package p\n{PROVIDER}"));
        let (bad, invalid) = parsed(
            &mut sources,
            "r/invalid.ko",
            r#"package r
fun consume(own value: String): Unit {}
fun invalid(): Unit { val v = "foreign".clone(); consume(v); println(v) }"#,
        );
        let mut inputs = if rooted {
            vec![
                SourceUnitInput::new("root", "p/view.ko", provider, &library),
                SourceUnitInput::new("root", "q/app.ko", source, &app),
            ]
        } else {
            vec![SourceUnitInput::memory_document(source, &app)]
        };
        if foreign {
            inputs.push(SourceUnitInput::new("root", "r/invalid.ko", bad, &invalid));
        }
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &env)
            .unwrap()
            .validate()
            .unwrap();
        let raw =
            check_compilation_unit_ownership(&sources, &inputs, &names, &env, &typed).unwrap();
        if foreign {
            assert!(
                raw.diagnostics()
                    .iter()
                    .any(|diagnostic| diagnostic.code().to_string() == "L0131"
                        && diagnostic.primary_span().source_id() == bad),
                "{:?}",
                raw.diagnostics()
            );
            assert!(raw.fresh_list_body_borrows().is_empty());
            assert!(raw.validate().is_err());
            continue;
        }
        if !early.is_empty() {
            assert!(
                raw.diagnostics()
                    .iter()
                    .any(|diagnostic| diagnostic.code().to_string() == "L0135"
                        && diagnostic.primary_span().source_id() == source),
                "{:?}",
                raw.diagnostics()
            );
            assert!(raw.fresh_list_body_borrows().is_empty());
            assert!(raw.validate().is_err());
            continue;
        }
        if jump != expected_jump {
            // Guide v0.95 (SPEC-1021 R-loop) permits loop-body borrow locals with nested guarded jumps,
            // while keeping the bounded fresh-list lowering fast path closed for this shape.
            assert!(raw.diagnostics().is_empty(), "{:?}", raw.diagnostics());
            assert!(raw.fresh_list_body_borrows().is_empty());
            assert!(raw.validate().is_ok());
            continue;
        }
        let declaration = |name| {
            index
                .declarations()
                .iter()
                .find(|d| d.name() == name)
                .unwrap()
        };
        let scan = declaration("scan");
        let unit = scan.source_unit();
        let [(for_id, body)] = app
            .ast()
            .statements()
            .iter()
            .filter_map(|(id, row)| match row.payload() {
                Statement::For { body, .. } => Some((id, *body)),
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one For");
        };
        let for_id = UnitStatementId::new(unit, for_id);
        let body = UnitStatementId::new(unit, body);
        let [jump] = app
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, row)| {
                (matches!(row.payload(), Expression::Continue { .. }) && !breaks
                    || matches!(row.payload(), Expression::Break { .. }) && breaks)
                    .then_some(UnitExpressionId::new(unit, id))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact Continue");
        };
        let checked = raw
            .validate()
            .unwrap_or_else(|bad| panic!("{:?}", bad.diagnostics()));
        let owned = checked.ownership();
        let plan = owned.iteration(for_id).unwrap();
        assert_eq!(plan.source_access(), UnitIterationSourceAccess::Shared);
        assert_eq!(plan.exits().len(), 3);
        let bindings = owned.borrow_results().bindings();
        let [binding] = bindings else {
            panic!("one actual lexical borrow");
        };
        let control = plan
            .fresh_local_borrow_guard(binding.binding(), binding.initializer(), binding.origin())
            .unwrap();
        assert_eq!(
            sources.slice(
                app.ast()
                    .expressions()
                    .get(control.expression())
                    .unwrap()
                    .span()
            ),
            Ok(format!("if (skip) {{ {expected_jump} }}").as_str())
        );
        let mut true_actions = vec![Action::EndElement(for_id)];
        let kind = if breaks {
            true_actions.extend([Action::FinishProvider(for_id), Action::EndSource(for_id)]);
            Exit::Break(jump)
        } else {
            Exit::Continue(jump)
        };
        let points = [
            (kind, Point::ControlTransfer(jump), true_actions),
            (
                Exit::Fallthrough,
                Point::AfterStatement(body),
                vec![Action::EndElement(for_id)],
            ),
        ];
        for (kind, point, actions) in points {
            let edge = plan
                .exits()
                .iter()
                .find(|edge| edge.kind() == kind)
                .unwrap();
            assert_eq!(edge.point(), point);
            assert_eq!(edge.actions(), actions);
            assert_eq!(
                owned
                    .borrow_results()
                    .ends()
                    .iter()
                    .filter(|row| row.binding() == binding.binding() && row.point() == point)
                    .count(),
                1
            );
        }
        let product =
            owned_compilation_unit_view(&sources, &inputs, &names, &env, &typed, &checked).unwrap();
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
            lower_owned_unit_with_entry(&product, declaration("entry").id())
        });
        let (program, main) = lowered.expect("ordinary guarded Unit lowering");
        verify_program(&program).unwrap();
        let llvm = crate::llvm::render_verified_program_with_entry(&program, main).unwrap();
        let module = program.module(main.module()).unwrap();
        let span = |name| {
            app.ast()
                .items()
                .get(declaration(name).root())
                .unwrap()
                .span()
        };
        let function = module
            .functions
            .iter()
            .find(|f| f.origin.span() == span("scan"))
            .unwrap();
        let provider_span = (if rooted { &library } else { &app })
            .ast()
            .items()
            .get(declaration("view").root())
            .unwrap()
            .span();
        assert!(routes.contains(&function.name), "actual Refine: {routes:?}");
        assert_physical_loop(
            &sources,
            function,
            |id| module.function(id).unwrap().origin.span(),
            span("sink"),
            provider_span,
            Some(breaks),
        );
        if native {
            use crate::native_tests::boxed_enum_tests::{
                assert_success, run_counted_allocations_in_order,
            };
            // Both empty Lists use the sentinel: 0 and 1 are their independent Strings.
            // Allocation 2 is the same caller List loaned to both nonempty scans.
            // The borrowed results are printed from Strings 3 and 4 respectively.
            // The true Break sees one element; the false arm always sees both.
            let output: &[u8] = if breaks {
                b"zero false\nzero true\ntwo true\nkept\ncaller first intact\ntwo false\nkept\nkept\ncaller second intact\n"
            } else {
                b"zero false\nzero true\ntwo true\nkept\nkept\ncaller first intact\ntwo false\nkept\nkept\ncaller second intact\n"
            };
            assert_success(
                &run_counted_allocations_in_order(&llvm, &[0, 1, 3, 4, 2]),
                output,
            );
        }
    }
}
