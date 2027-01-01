//! TM03 — exact previously native-passed capability probes, ordinary SSA/LLVM only.
//!
//! This is an opt-in census, not a guessed Refine admission claim. Each worker
//! is emitted by the normal final Basic Unit; the actual completed route is
//! recorded before checking its source-qualified cleanup. No native rerun.

use super::{SymbolKind, observe};
use crate::ssa::{
    borrow_memory_test_support::borrowed_cleanup_carrier::{instructions, parameter, result},
    model::{
        BlockId, ComparisonOperator, Edge, EntityId, Function, LoanKind, Operation, Origin,
        PlaceAccess, ScalarConstant, TerminatorKind,
    },
    refine_subset_tests::from_same_producer,
    unit_lower::lower_owned_unit_with_entry,
    unit_lower_test_support::parsed,
};
use lang_frontend::{
    analysis::analyze_final_basic_unit_ownership,
    name_resolution::{
        DeclarationId, SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
    },
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as Exit, UnitIterationSourceAccess, UnitLoanTarget,
        owned_compilation_unit_view,
    },
    parser::{Expression, Statement},
    source::{SourceId, SourceMap, Span},
    type_checking::{
        UnitCallTarget, UnitExpressionId, UnitStatementId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};
use std::collections::BTreeSet;

#[path = "tm03_operands.rs"]
mod operands;
use operands::{Guard, GuardKind};

const MAIN: &str = include_str!("tm03_fixtures/project_main.ko.in");

#[derive(Clone, Copy)]
struct Fixture {
    name: &'static str,
    single: &'static str,
    provider: &'static str,
    skip: &'static str,
}

fn one<T>(mut rows: impl Iterator<Item = T>, what: &str) -> T {
    let row = rows.next().unwrap_or_else(|| panic!("missing {what}"));
    assert!(rows.next().is_none(), "duplicate {what}");
    row
}

// The fixture bytes are the four original single/provider probes from
// 2026-12-31's TM03 native receipt on main 9d6c, not rewritten controls.
macro_rules! case {
    ($single:ident, $project:ident, $name:literal, $skip:literal) => {
        #[test]
        #[ignore = "TM03 ordinary Array provider route and exact cleanup census"]
        fn $single() {
            check(
                Fixture {
                    name: $name,
                    single: include_str!(concat!("tm03_fixtures/", $name, "_single.ko.in")),
                    provider: include_str!(concat!("tm03_fixtures/", $name, "_provider.ko.in")),
                    skip: $skip,
                },
                false,
            );
        }
        #[test]
        #[ignore = "TM03 ordinary Array provider route and exact cleanup census"]
        fn $project() {
            check(
                Fixture {
                    name: $name,
                    single: include_str!(concat!("tm03_fixtures/", $name, "_single.ko.in")),
                    provider: include_str!(concat!("tm03_fixtures/", $name, "_provider.ko.in")),
                    skip: $skip,
                },
                true,
            );
        }
    };
}
case!(
    tm03_factory_array_long_memory,
    tm03_factory_array_long_project,
    "long",
    "item==7L"
);
case!(
    tm03_factory_array_float_memory,
    tm03_factory_array_float_project,
    "float",
    "item==7.0f"
);
case!(
    tm03_factory_array_string_memory,
    tm03_factory_array_string_project,
    "string",
    "item==\"skip\""
);
case!(
    tm03_factory_array_resource_memory,
    tm03_factory_array_resource_project,
    "resource",
    "item.n==7"
);

fn check(fixture: Fixture, project: bool) {
    let layout = if project { "project" } else { "memory" };
    let mut sources = SourceMap::new();
    let (provider_source, provider) = parsed(
        &mut sources,
        if project {
            "app/Provider.ko"
        } else {
            "main.ko"
        },
        if project {
            fixture.provider
        } else {
            fixture.single
        },
    );
    let main_file = project.then(|| parsed(&mut sources, "app/Main.ko", MAIN));
    let main_source = main_file.as_ref().map_or(provider_source, |(id, _)| *id);
    let inputs = if let Some((id, main)) = &main_file {
        vec![
            SourceUnitInput::new("src", "app/Provider.ko", provider_source, &provider),
            SourceUnitInput::new("src", "app/Main.ko", *id, main),
        ]
    } else {
        vec![SourceUnitInput::memory_document(provider_source, &provider)]
    };
    assert_eq!(
        sources.source_text(provider_source),
        Ok(if project {
            fixture.provider
        } else {
            fixture.single
        })
    );
    if project {
        assert_ne!(provider_source, main_source);
        assert_eq!(sources.source_text(main_source), Ok(MAIN));
    }
    let (names_env, types_env) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_env)
        .unwrap()
        .validate()
        .expect("actual original names");
    let declaration = |source: SourceId, name: &str| {
        one(
            names.names().index().declarations().iter().filter(|row| {
                row.kind() == SymbolKind::Function
                    && row.name() == name
                    && row.name_span().source_id() == source
            }),
            "source-qualified function",
        )
        .id()
    };
    let worker = declaration(provider_source, "f");
    let factory = declaration(provider_source, "make");
    let main = declaration(main_source, "main");
    let span = |id: DeclarationId| {
        let row = &names.names().index().declarations()[id.index()];
        assert_eq!(row.id(), id);
        let file = inputs
            .iter()
            .find(|file| file.source_id() == row.name_span().source_id())
            .unwrap();
        file.parsed().ast().items().get(row.root()).unwrap().span()
    };
    let [worker_span, factory_span, main_span] = [worker, factory, main].map(span);
    let source_unit = names.names().index().declarations()[worker.index()].source_unit();
    let ast = provider.ast();
    let expression = |text: &str| {
        let (id, node) = one(
            ast.expressions().iter().filter(|(_, node)| {
                let span = node.span();
                span.source_id() == worker_span.source_id()
                    && span.start() >= worker_span.start()
                    && span.end() <= worker_span.end()
                    && sources.slice(span) == Ok(text)
            }),
            text,
        );
        (UnitExpressionId::new(source_unit, id), node.span())
    };
    let (source, source_span) = expression("make()");
    let (loop_stmt, loop_node) = one(ast.statements().iter().filter(|(_, node)| {
            matches!(node.payload(), Statement::For { source: expr, .. } if *expr == source.expression())
        }), "actual authored for with this provider");
    let statement = UnitStatementId::new(source_unit, loop_stmt);
    assert_eq!(loop_node.span().source_id(), provider_source);
    let (cont, _) = expression("continue");
    let (ret, ret_span) = expression("return mode");
    let (brk, _) = expression("break");
    let (_, tail_span) = expression("return 0");
    assert!(matches!(
        ast.expressions().get(cont.expression()).unwrap().payload(),
        Expression::Continue { .. }
    ));
    assert!(matches!(
        ast.expressions().get(brk.expression()).unwrap().payload(),
        Expression::Break { .. }
    ));
    assert!(matches!(
        ast.expressions().get(ret.expression()).unwrap().payload(),
        Expression::Return { value: Some(_), .. }
    ));
    let skip_kind = match fixture.name {
        "long" => GuardKind::Long,
        "float" => GuardKind::Float,
        "string" => GuardKind::String,
        "resource" => GuardKind::Resource,
        _ => unreachable!("exact frozen TM03 family"),
    };
    let guards = [
        (fixture.skip, skip_kind),
        ("mode == 9", GuardKind::Mode(9)),
        ("mode == 1", GuardKind::Mode(1)),
    ]
    .map(|(text, kind)| {
        let (id, span) = expression(text);
        let Expression::Binary {
            left,
            right,
            operator: lang_frontend::parser::BinaryOperator::Equal,
            ..
        } = ast.expressions().get(id.expression()).unwrap().payload()
        else {
            panic!("authored guard equality");
        };
        Guard {
            span,
            left: ast.expressions().get(*left).unwrap().span(),
            right: ast.expressions().get(*right).unwrap().span(),
            kind,
        }
    });

    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types_env).unwrap();
    let final_types =
        complete_compilation_unit_types(&sources, &inputs, &names, &types_env, &typed)
            .expect("exact original type admission")
            .to_owned_receipt();
    let (checked, special) = analyze_final_basic_unit_ownership(
        &sources,
        &inputs,
        &names,
        &types_env,
        typed,
        &final_types,
    )
    .unwrap();
    assert!(
        special.is_none(),
        "ordinary final Basic, not prepared mixed cleanup"
    );
    let (typed, owned) = checked.into_result().expect("ordinary Basic ownership");
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let owned = owned.validate().expect("exact ordinary ownership");
    let call = typed.types().call(source).unwrap();
    assert_eq!(call.target(), UnitCallTarget::Declaration(factory));
    assert!(call.arguments().is_empty());
    for jump in [cont, ret, brk] {
        assert_eq!(typed.types().expression_falls_through(jump), Some(false));
    }

    let view = owned_compilation_unit_view(&sources, &inputs, &names, &types_env, &typed, &owned)
        .unwrap()
        .with_final_types(&final_types)
        .unwrap();
    // Observe this same lowering once for every capability representative.
    // The previous successful census logs did not retain passing stdout.
    let (((lowered, routes), [resource_gate, scalar_text_gate]), _) =
        crate::ssa::refine::route_gate_trace::observe_partial(&[worker_span], || {
            let lowered = observe(|| lower_owned_unit_with_entry(&view, main));
            let gates = ["resource-factory", "scalar-text-factory"].map(|stage| {
                crate::ssa::refine::route_gate_trace::observed_factory_stage(
                    worker_span,
                    source_span,
                    stage,
                )
            });
            (lowered, gates)
        });
    let (program, entry) = lowered.expect("ordinary actual Unit emits");
    crate::ssa::verify::verify_program(&program).expect("actual program verifies");
    crate::llvm::render_verified_program_with_entry(&program, entry).expect("actual LLVM verifies");
    let module = program.module(entry.module()).unwrap();
    let main_body = module.function(entry).unwrap();
    assert_eq!(main_body.origin, Origin::Source(main_span));
    let emitted = |span| {
        one(
            module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(span)),
            "exact source-emitted function",
        )
    };
    let f = emitted(worker_span);
    let make = emitted(factory_span);
    let key = (f.name.clone(), worker_span.start(), worker_span.end());
    let route = one(
        routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route)),
        "exact actual worker route",
    );
    println!(
        "tm03\t{}\t{layout}\t{route}\t{:?}\t{worker_span:?}",
        fixture.name,
        f.id()
    );
    assert!(
        matches!(route, "refine" | "compatibility" | "legacy-no-refine-entry"),
        "unexpected ordinary worker route: {route}"
    );
    assert_eq!(main_body.instructions.iter().filter(|inst| matches!(inst.operation, Operation::DirectCall { callee, .. } if callee == f.id())).count(), 3);
    let main_ast = main_file.as_ref().map_or(ast, |(_, file)| file.ast());
    for (spelling, value) in [("f(9)", 9), ("f(1)", 1), ("f(2)", 2)] {
        let call = one(
            main_body.instructions.iter().filter(|inst| {
                matches!(inst.operation, Operation::DirectCall { callee, .. } if callee == f.id())
                    && inst.origin.span().source_id() == main_source
                    && sources.slice(inst.origin.span()) == Ok(spelling)
            }),
            "exact authored mode dispatch",
        );
        let (_, node) = one(
            main_ast.expressions().iter().filter(|(_, node)| {
                node.span() == call.origin.span()
                    && matches!(node.payload(), Expression::Call { .. })
            }),
            "the actual authored main call",
        );
        let Expression::Call { arguments, .. } = node.payload() else {
            unreachable!()
        };
        let [argument] = arguments.as_slice() else {
            panic!("one authored mode literal")
        };
        assert!(argument.named_prefix.is_none() && argument.mode_marker.is_none());
        let argument_span = main_ast.expressions().get(argument.value).unwrap().span();
        assert_eq!(sources.slice(argument_span).unwrap(), value.to_string());
        operands::assert_mode_argument(main_body, call, value, argument_span);
    }

    let facts = owned.ownership();
    let plan = one(
        facts
            .iterations()
            .iter()
            .filter(|plan| plan.descriptor().statement() == statement),
        "one actual iteration plan",
    );
    assert_eq!(plan.descriptor().source(), source);
    assert_eq!(plan.source_access(), UnitIterationSourceAccess::Temporary);
    assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(source)));
    let binding = one(plan.bindings().iter(), "one item binding");
    let ends = [
        Exit::Continue(cont),
        Exit::Return(ret),
        Exit::Break(brk),
        Exit::Exhaustion,
        Exit::Fallthrough,
    ];
    assert_eq!(plan.exits().len(), ends.len());
    for kind in ends {
        let exit = one(
            plan.exits().iter().filter(|exit| exit.kind() == kind),
            "one authored exit",
        );
        if let Exit::Continue(jump) | Exit::Return(jump) | Exit::Break(jump) = kind {
            assert_eq!(exit.point(), UnitDropPoint::ControlTransfer(jump));
        }
        assert_eq!(
            facts.iteration_cleanup_at(exit.point()),
            Some(exit.actions())
        );
        let terminal = matches!(kind, Exit::Return(_) | Exit::Break(_) | Exit::Exhaustion);
        let exhausted = kind == Exit::Exhaustion;
        let actions = exit.actions();
        let matching = |wanted: &Action| {
            actions
                .iter()
                .enumerate()
                .filter_map(|(i, a)| (a == wanted).then_some(i))
                .collect::<Vec<_>>()
        };
        let element = matching(&Action::EndElement(statement));
        let named = matching(&Action::EndBinding {
            statement,
            symbol: binding.symbol(),
        });
        let finish = matching(&Action::FinishProvider(statement));
        let end = matching(&Action::EndSource(statement));
        let drops = actions
            .iter()
            .enumerate()
            .filter_map(|(i, a)| match a {
                Action::Drop(drop) if drop.target() == UnitDropTarget::Temporary(source) => {
                    Some((i, drop))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(element.len(), usize::from(!exhausted), "{kind:?}");
        assert_eq!(named.len(), usize::from(!exhausted), "{kind:?}");
        if !exhausted {
            assert!(named[0] < element[0]);
        }
        if terminal {
            let [finish] = finish.as_slice() else {
                panic!("one FinishProvider {kind:?}")
            };
            let [end] = end.as_slice() else {
                panic!("one EndSource {kind:?}")
            };
            let [(position, drop)] = drops.as_slice() else {
                panic!("one exact owner drop {kind:?}")
            };
            assert!(finish < end && end < position);
            assert!(element.first().is_none_or(|i| i < finish));
            assert_eq!(drop.point(), exit.point());
            assert_eq!(drop.value_origin(), source_span);
            assert!(!drop.is_conditional_temporary());
            assert_eq!(
                one(
                    facts
                        .drops()
                        .iter()
                        .filter(|row| row.point() == exit.point()
                            && row.target() == UnitDropTarget::Temporary(source)),
                    "actual shared drop fact"
                ),
                *drop
            );
        } else {
            assert!(finish.is_empty() && end.is_empty() && drops.is_empty());
            assert!(!facts.drops().iter().any(|row| row.point() == exit.point()
                && row.target() == UnitDropTarget::Temporary(source)));
        }
        println!(
            "tm03\t{}\t{layout}\t{kind:?}\t{:?}",
            fixture.name,
            exit.point()
        );
    }
    physical(f, make, source_span, guards, ret_span, tail_span);
    assert_eq!(route, "refine", "exact provider route remains unretired");
    if fixture.name == "resource" {
        assert_eq!(resource_gate, [true], "one exact ordinary resource anchor");
        assert!(
            !scalar_text_gate.contains(&true),
            "resource used scalar/text anchor"
        );
    } else {
        assert_eq!(
            scalar_text_gate,
            [true],
            "one exact ordinary scalar/text anchor"
        );
        assert!(
            !resource_gate.contains(&true),
            "other capability used resource anchor"
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cleanup {
    Element,
    Source,
    Provider,
}

struct Physical<'a> {
    body: &'a Function,
    owner: EntityId,
    source: EntityId,
    element: EntityId,
    header: BlockId,
    cursor: EntityId,
    cursor_slot: usize,
}

impl Physical<'_> {
    fn same(&self, actual: EntityId, expected: EntityId) -> bool {
        from_same_producer(self.body, actual, expected)
    }

    // Follow actual control edges, including shared cleanup blocks. Do not
    // count global Drop instructions: two authored exits may share one block.
    fn path(
        &self,
        start: BlockId,
        expected: &[Cleanup],
        returning: Option<(Span, bool)>,
    ) -> Option<BlockId> {
        let mut found = Vec::new();
        let mut next = start;
        let mut seen = BTreeSet::new();
        let mut ordered = Vec::new();
        let mut element_end = None;
        let mut backedge = None;
        loop {
            if next == self.header {
                assert!(returning.is_none(), "terminal exit retained its provider");
                break;
            }
            assert!(seen.insert(next), "unexpected cycle on exit cleanup path");
            let block = self.body.block(next).unwrap();
            for inst in instructions(self.body, next).unwrap() {
                ordered.push(inst.id);
                match inst.operation {
                    Operation::BorrowEnd { loan }
                        if self.same(EntityId::Loan(loan), self.element) =>
                    {
                        assert!(element_end.replace(ordered.len() - 1).is_none());
                        found.push(Cleanup::Element)
                    }
                    Operation::BorrowEnd { loan }
                        if self.same(EntityId::Loan(loan), self.source) =>
                    {
                        found.push(Cleanup::Source)
                    }
                    Operation::Drop { owner } if self.same(EntityId::Value(owner), self.owner) => {
                        found.push(Cleanup::Provider)
                    }
                    _ => {}
                }
            }
            let terminator = block.terminator.as_ref().unwrap();
            match &terminator.kind {
                TerminatorKind::Branch(edge) => {
                    if edge.target == self.header {
                        let step =
                            operands::cursor_step(self.body, edge, self.cursor, self.cursor_slot);
                        let step_at = ordered
                            .iter()
                            .position(|id| *id == step)
                            .expect("actual cursor advance in this continuing path");
                        assert!(
                            element_end.expect("continuing path ended its current element")
                                < step_at,
                            "the next cursor is delivered after this round's element ends"
                        );
                        assert!(backedge.replace(next).is_none());
                        // Continue/fallthrough both transport the *same* live
                        // source loan and hidden owner to the next cursor round.
                        for entity in [self.owner, self.source] {
                            assert!(
                                edge.arguments.iter().any(|arg| self.same(*arg, entity)),
                                "backedge loses actual provider identity"
                            );
                        }
                    }
                    next = edge.target;
                }
                TerminatorKind::Return { values } => {
                    let (expected_span, returns_mode) =
                        returning.expect("continuing path returned");
                    assert_eq!(terminator.origin.span(), expected_span);
                    let [value] = values.as_slice() else {
                        panic!("one authored Int return")
                    };
                    {
                        // Actual early return copies the original Borrow formal,
                        // while a Break proceeds to the authored tail zero.
                        let entry = self.body.block(self.body.entry_block().unwrap()).unwrap();
                        let [formal @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
                            panic!("worker mode is a Borrow formal")
                        };
                        let returned = EntityId::Value(*value);
                        assert!(self.body.instructions.iter().any(|inst| {
                            if !inst.results.iter().any(|result| self.same(returned, *result)) { return false; }
                            if returns_mode {
                                matches!(inst.operation, Operation::Read { source: PlaceAccess::Loan(loan) } if self.same(EntityId::Loan(loan), *formal))
                            } else {
                                inst.operation == Operation::Constant(ScalarConstant::Integer(0))
                                    && inst.origin.span().source_id() == expected_span.source_id()
                                    && inst.origin.span().start() >= expected_span.start()
                                    && inst.origin.span().end() <= expected_span.end()
                            }
                        }), "return value must come from the real mode or authored tail for this exit");
                    }
                    break;
                }
                other => panic!("unexpected exit cleanup branch {other:?}"),
            }
        }
        assert_eq!(
            found, expected,
            "exact physical cleanup on selected actual edge"
        );
        assert_eq!(backedge.is_some(), returning.is_none());
        backedge
    }
}

fn physical(
    f: &Function,
    make: &Function,
    source_span: Span,
    guards: [Guard; 3],
    ret: Span,
    tail: Span,
) {
    let call = one(f.instructions.iter().filter(|inst| matches!(inst.operation, Operation::DirectCall { callee, .. } if callee == make.id())), "actual factory evaluation");
    assert_eq!(call.origin, Origin::Source(source_span));
    let [owner @ EntityId::Value(root_owner)] = call.results.as_slice() else {
        panic!("actual provider owner")
    };
    let place = one(
        f.instructions
            .iter()
            .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::RootPlace { owner }, [EntityId::Place(place)])
                    if owner == root_owner =>
                {
                    Some(*place)
                }
                _ => None,
            }),
        "actual provider root place",
    );
    let shared = |place| {
        one(
            f.instructions.iter().filter_map(|inst| {
                match (&inst.operation, inst.results.as_slice()) {
                    (
                        Operation::BorrowBegin {
                            place: at,
                            kind: LoanKind::Shared,
                        },
                        [loan @ EntityId::Loan(_)],
                    ) if *at == place => Some(*loan),
                    _ => None,
                }
            }),
            "actual shared loan",
        )
    };
    let source = shared(place);
    let (element_place, index, element_block) = one(
        f.instructions
            .iter()
            .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::ContainerElementPlace { owner, index }, [EntityId::Place(place)])
                    if from_same_producer(f, *owner, source) =>
                {
                    Some((*place, EntityId::Value(*index), inst.block))
                }
                _ => None,
            }),
        "actual source-backed element",
    );
    let element = shared(element_place);
    assert_ne!(source, element);
    let length = one(
        f.instructions
            .iter()
            .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::ContainerLength { owner }, [length @ EntityId::Value(_)])
                    if from_same_producer(f, *owner, source) =>
                {
                    Some(*length)
                }
                _ => None,
            }),
        "actual provider length",
    );
    let compare = one(f.instructions.iter().filter(|inst| {
        matches!(inst.operation, Operation::Compare { operator: ComparisonOperator::LessThan, right, .. } if from_same_producer(f, EntityId::Value(right), length))
    }), "cursor < source length");
    let Operation::Compare { left, .. } = compare.operation else {
        unreachable!()
    };
    let cursor = EntityId::Value(left);
    let (cursor_header, cursor_slot) = parameter(f, cursor).expect("real header cursor column");
    assert_eq!(cursor_header, compare.block);
    assert!(
        operands::transported(f, index, cursor),
        "element index must be this header's current cursor"
    );
    let [EntityId::Value(condition)] = compare.results.as_slice() else {
        panic!("cursor compare value")
    };
    let head = f.block(compare.block).unwrap();
    let TerminatorKind::Conditional {
        condition: selected,
        when_true,
        when_false,
    } = &head.terminator.as_ref().unwrap().kind
    else {
        panic!("actual cursor branch")
    };
    assert_eq!(condition, selected);
    // Only the true cursor edge reaches the authored first comparison;
    // exhaustion must not run a body guard.
    assert_ne!(when_true.target, when_false.target);
    let entry = f.block(f.entry_block().unwrap()).unwrap();
    let [mode @ EntityId::Loan(_)] = entry.parameters.as_slice() else {
        panic!("one actual shared mode formal")
    };
    let condition_edges = |guard: Guard| {
        one(
            f.blocks.iter().filter_map(|block| {
                let term = block.terminator.as_ref()?;
                let TerminatorKind::Conditional {
                    condition,
                    when_true,
                    when_false,
                } = &term.kind
                else {
                    return None;
                };
                let condition = result(f, EntityId::Value(*condition))?;
                if condition.origin != Origin::Source(guard.span) {
                    return None;
                }
                operands::assert_guard(f, condition, guard, *mode, element);
                assert_ne!(when_true.target, when_false.target);
                Some((block.id, when_true, when_false))
            }),
            "source-authenticated guard edges",
        )
    };
    let [skip, early, stop] = guards.map(condition_edges);
    let reaches = |edge: &Edge, target: BlockId| {
        let mut at = edge.target;
        let mut seen = BTreeSet::new();
        while at != target {
            assert!(seen.insert(at), "cycle before authored guard");
            let term = f.block(at).unwrap().terminator.as_ref().unwrap();
            let TerminatorKind::Branch(branch) = &term.kind else {
                panic!("authored guard is bypassed")
            };
            at = branch.target;
        }
    };
    reaches(when_true, element_block);
    reaches(when_true, skip.0);
    reaches(skip.2, early.0);
    reaches(early.2, stop.0);
    let p = Physical {
        body: f,
        owner: *owner,
        source,
        element,
        header: compare.block,
        cursor,
        cursor_slot,
    };
    let continuing = p
        .path(skip.1.target, &[Cleanup::Element], None)
        .expect("actual Continue backedge");
    let fallthrough = p
        .path(stop.2.target, &[Cleanup::Element], None)
        .expect("actual fallthrough backedge");
    operands::assert_header_inputs(
        f,
        compare.block,
        cursor_slot,
        [*owner, source],
        BTreeSet::from([continuing, fallthrough]),
    );
    let terminal = [Cleanup::Element, Cleanup::Source, Cleanup::Provider];
    assert!(
        p.path(early.1.target, &terminal, Some((ret, true)))
            .is_none()
    );
    assert!(
        p.path(stop.1.target, &terminal, Some((tail, false)))
            .is_none()
    );
    assert!(
        p.path(
            when_false.target,
            &[Cleanup::Source, Cleanup::Provider],
            Some((tail, false)),
        )
        .is_none()
    );
}

/// The new resource gate alone must reject legal adjacent shapes. Neither an
/// independently supported future route nor a structured rejection substitutes
/// for evidence that this narrow gate itself stayed closed.
#[test]
#[ignore = "TM03 resource anchor negative controls"]
fn tm03_resource_array_anchor_rejects_adjacent_shapes() {
    let original = include_str!("tm03_fixtures/resource_single.ko.in");
    for (label, replaced) in [
        (
            "mutable field",
            original.replace("val n: Int", "var n: Int"),
        ),
        (
            "wrong guard source",
            original.replace("item.n==7", "mode==7"),
        ),
        (
            "second effect",
            original.replace(
                "println(\"visit\")",
                "println(\"visit\")\n        println(\"extra\")",
            ),
        ),
    ] {
        assert_ne!(replaced, original);
        reject_adjacent_anchor(label, &replaced, "make()", "resource-factory");
    }
}

#[test]
#[ignore = "TM03 scalar/text anchor negative controls"]
fn tm03_scalar_text_array_anchor_rejects_adjacent_shapes() {
    let long = include_str!("tm03_fixtures/long_single.ko.in");
    let float = include_str!("tm03_fixtures/float_single.ko.in");
    let string = include_str!("tm03_fixtures/string_single.ko.in");
    for (label, original, replaced, provider) in [
        (
            "Long wrong guard root",
            long,
            long.replace("item==7L", "mode==7"),
            "make()",
        ),
        (
            "Float argument-bearing factory",
            float,
            float
                .replace("fun make()", "fun make(unused: Int)")
                .replace("in make()", "in make(0)"),
            "make(0)",
        ),
        (
            "String nonliteral comparison",
            string,
            string.replace("item==\"skip\"", "item==item"),
            "make()",
        ),
        (
            "String extra effect",
            string,
            string.replace(
                "println(\"visit\")",
                "println(\"visit\")\n        println(\"extra\")",
            ),
            "make()",
        ),
    ] {
        assert_ne!(replaced, original);
        reject_adjacent_anchor(label, &replaced, provider, "scalar-text-factory");
    }
}

fn reject_adjacent_anchor(label: &str, replaced: &str, provider_text: &str, anchor: &'static str) {
    use super::super::UnitSource;
    use crate::ssa::refine::route_gate_trace;
    for rooted in [false, true] {
        let text = if rooted {
            format!("package app\n{replaced}")
        } else {
            replaced.to_owned()
        };
        let unit = if rooted {
            UnitSource::analyze_rooted("app/main.ko", &text)
        } else {
            UnitSource::analyze("main.ko", &text)
        }
        .expect("legal adjacent resource array source");
        unit.assert_frontend_clean();
        let main = unit.declaration("main", SymbolKind::Function);
        let worker = unit.declaration("f", SymbolKind::Function);
        let scope = unit.declaration_span(worker);
        let provider = one(
            unit.parsed()
                .ast()
                .expressions()
                .iter()
                .filter_map(|(_, row)| {
                    let span = row.span();
                    (span.source_id() == scope.source_id()
                        && scope.start() <= span.start()
                        && span.end() <= scope.end()
                        && unit.sources().slice(span) == Ok(provider_text))
                    .then_some(span)
                }),
            "one adjacent actual resource provider",
        );
        let ((lowered, gate), _) = route_gate_trace::observe_partial(&[scope], || {
            let lowered = unit.lower_entry(main);
            let gate = route_gate_trace::observed_factory_stage(scope, provider, anchor);
            (lowered, gate)
        });
        assert_eq!(
            gate,
            [false],
            "{label} must visit and reject its narrow anchor"
        );
        let (program, entry) = lowered.expect("the ordinary legal neighbor still emits");
        crate::ssa::verify::verify_program(&program).expect("ordinary neighbor verifies");
        crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("ordinary neighbor renders");
    }
}
