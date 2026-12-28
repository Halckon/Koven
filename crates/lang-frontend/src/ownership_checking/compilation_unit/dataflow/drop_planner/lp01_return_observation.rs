//! Source-qualified private observation of the actual two-outer transfer gate.
use super::*;
use crate::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{UnitDropPoint, UnitDropTarget, compilation_unit::formed_tests::Fixture},
    parser::NameMarker,
    source::SourceId,
};
use partial_resource::fresh_loop::TransferExit;
use std::cell::RefCell;
pub(super) mod nested_break;

#[derive(Debug)]
struct Trace {
    source: SourceId,
    roots: [UnitSymbolId; 3],
    identity: GuardIdentity,
    gates: Vec<(TransferExit, bool)>,
    watches: Vec<bool>,
    finished: Vec<Finished>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GuardIdentity {
    pub(super) loop_condition: UnitExpressionId,
    pub(super) split: UnitExpressionId,
    pub(super) transfer: UnitExpressionId,
    pub(super) condition: UnitExpressionId,
    pub(super) arm: UnitStatementId,
    pub(super) jump: UnitExpressionId,
}

#[derive(Debug)]
struct Finished {
    drops: Vec<UnitDropFact>,
    deferred: Vec<UnitOwnershipDeferredFact>,
    plans: usize,
}

thread_local! {
    static ACTIVE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

struct Reset;
impl Drop for Reset {
    fn drop(&mut self) {
        ACTIVE.with(|slot| {
            let _ = slot.take();
        });
    }
}

fn observe<T>(trace: Trace, run: impl FnOnce() -> T) -> (T, Trace) {
    ACTIVE.with(|slot| {
        assert!(slot.borrow().is_none());
        assert!(slot.replace(Some(trace)).is_none());
    });
    let _reset = Reset;
    let actual = run();
    let trace = ACTIVE.with(|slot| slot.take().unwrap());
    (actual, trace)
}

fn matching(trace: &Trace, checker: &Checker<'_>) -> bool {
    trace.source == checker.parsed.source_id()
        && trace.identity.loop_condition.source_unit() == checker.source_unit
        && checker.mixed_loop.is_some()
}

pub(super) fn guard(
    checker: &Checker<'_>,
    roots: (UnitSymbolId, Option<UnitSymbolId>, UnitSymbolId),
    identity: GuardIdentity,
    role: TransferExit,
    rejected: bool,
) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(trace) = slot.as_mut() else { return };
        if !matching(trace, checker) || identity.jump != trace.identity.jump {
            return;
        }
        assert_eq!(
            roots,
            (trace.roots[0], Some(trace.roots[1]), trace.roots[2])
        );
        assert_eq!(identity, trace.identity);
        trace.gates.push((role, rejected));
    });
}

pub(super) fn watch(checker: &Checker<'_>, condition: ExpressionId, created: bool) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(trace) = slot.as_mut() else { return };
        if matching(trace, checker)
            && checker.unit_expression(condition) == trace.identity.loop_condition
        {
            trace.watches.push(created);
        }
    });
}

pub(super) fn finish(planner: &DropPlanner<'_, '_>) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(trace) = slot.as_mut() else { return };
        if !matching(trace, planner.checker) {
            return;
        }
        let drops = planner
            .facts
            .iter()
            .map(|row| row.into_unit(planner.checker.source_unit))
            .filter(|row| matches!(row.target(), UnitDropTarget::Named(root) if trace.roots.contains(&root)))
            .collect();
        let plans = planner.partial_resource.mixed_loop_plans.as_ref().map_or(0, Vec::len);
        trace.finished.push(Finished {
            drops,
            deferred: planner.resource_deferred.clone(),
            plans,
        });
    });
}

// Use declaration name identity, not the equally spelled show(item) formal.
fn lexical_root(fixture: &Fixture, name: &str, initializer: ExpressionId) -> UnitSymbolId {
    let unit = fixture.source(0);
    let file = &fixture.parsed[0];
    let [marker] = file
        .ast()
        .items()
        .iter()
        .filter_map(|(_, item)| {
            let Item::Variable {
                name: NameMarker::Present(marker),
                initializer: actual,
                ..
            } = item.payload()
            else {
                return None;
            };
            (*actual == initializer && fixture.sources.slice(*marker) == Ok(name))
                .then_some(*marker)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact lexical root {name}")
    };
    let resolution = fixture.names.names().source_units()[unit.index()].resolution();
    let [symbol] = resolution
        .symbols()
        .iter()
        .filter(|symbol| {
            symbol.name() == name
                && symbol.kind() == SymbolKind::Variable
                && !symbol.is_synthetic()
                && symbol.span() == marker
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique source-qualified variable {name}")
    };
    UnitSymbolId::new(unit, symbol.id())
}

#[test]
fn original_two_outer_return_seals_actual_dual_exit_rows() {
    const SOURCE: &str = include_str!(
        "../../../../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
    );
    let before = r#"if (i == 3) { println("jump"); continue }"#;
    let after = r#"if (i == 3) { println("jump"); return }"#;
    assert_eq!(SOURCE.matches(before).count(), 1);
    let returned = SOURCE.replacen(before, after, 1);
    for (variant, source, guard, role) in [
        (
            "continue",
            SOURCE.to_owned(),
            "i < 4",
            TransferExit::Continue,
        ),
        (
            "zero",
            returned.replace("i < 4", "i < 0"),
            "i < 0",
            TransferExit::Return,
        ),
        (
            "moved-return-i2",
            returned.replace("i == 3", "i == 2"),
            "i < 4",
            TransferExit::Return,
        ),
        (
            "retained-return-i3",
            returned,
            "i < 4",
            TransferExit::Return,
        ),
    ] {
        for rooted in [false, true] {
            // The actual six public outcomes are already measured. Here the
            // existing private mixed ownership analysis is exercised once per
            // exact source, using its own MemoryDocument/Rooted graph layouts.
            let fixture = Fixture::standard_source("lp01-two-outer-return.ko", &source, rooted);
            let unit = fixture.source(0);
            let qualify = |text| UnitExpressionId::new(unit, fixture.expression(0, text));
            let split = qualify(r#"if (take) { sink(item) } else { println("retain") }"#);
            let condition = qualify(guard);
            // The source already has a bare return in no other function;
            // the actual source AST establishes the selected transfer.
            let word = if role == TransferExit::Continue {
                "continue"
            } else {
                "return"
            };
            let jump = qualify(word);
            let ty = fixture.typed.types();
            let ast = fixture.parsed[0].ast();
            let node = ast.expressions().get(jump.expression()).unwrap();
            assert!(match role {
                TransferExit::Continue => matches!(node.payload(), Expression::Continue { .. }),
                TransferExit::Return =>
                    matches!(node.payload(), Expression::Return { value: None, .. }),
                TransferExit::Break => false,
            });
            assert_eq!(ty.expression_falls_through(jump), Some(false));

            // Authenticate the actual loop body, split, and guarded transfer
            // from their parsed statement/expression ownership, not from the
            // existence of an equally spelled jump.
            let [loop_body] = ast
                .statements()
                .iter()
                .filter_map(|(_, row)| {
                    let Statement::While {
                        condition: actual,
                        body,
                        ..
                    } = row.payload()
                    else {
                        return None;
                    };
                    (*actual == condition.expression()).then_some(*body)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored while")
            };
            let elements = |scope| match ast.statements().get(scope).unwrap().payload() {
                Statement::Block { elements } | Statement::ControlBody { elements } => {
                    elements.as_slice()
                }
                _ => panic!("actual lexical block"),
            };
            let expression = |stmt| match ast.statements().get(stmt).unwrap().payload() {
                Statement::Expression { expression } => Some(*expression),
                _ => None,
            };
            let [_, split_statement, rest @ ..] = elements(loop_body) else {
                panic!("actual fresh birth and split")
            };
            assert_eq!(expression(*split_statement), Some(split.expression()));
            let [transfer] = rest
                .iter()
                .filter_map(|&stmt| {
                    let id = expression(stmt)?;
                    let Expression::If {
                        condition,
                        then_branch,
                        else_branch: None,
                        ..
                    } = ast.expressions().get(id).ok()?.payload()
                    else {
                        return None;
                    };
                    let (&last, _) = elements(*then_branch).split_last()?;
                    (expression(last) == Some(jump.expression())).then_some((
                        id,
                        *condition,
                        *then_branch,
                    ))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual guarded transfer with the exact final taken-arm jump")
            };
            let (transfer, transfer_condition, transfer_arm) = transfer;
            assert_eq!(
                UnitExpressionId::new(unit, transfer_condition),
                qualify(if variant == "moved-return-i2" {
                    "i == 2"
                } else {
                    "i == 3"
                })
            );
            let Expression::If {
                condition: split_condition,
                ..
            } = ast.expressions().get(split.expression()).unwrap().payload()
            else {
                panic!("actual authored split")
            };
            let source_ref = |id: ExpressionId, symbol: UnitSymbolId| {
                let span = ast.expressions().get(id).unwrap().span();
                let [reference] = fixture.names.names().references_at(unit, span) else {
                    panic!("unique actual condition reference")
                };
                assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(symbol));
                assert!(matches!(
                    ast.expressions().get(id).unwrap().payload(),
                    Expression::Name
                ));
            };
            let loop_counter = fixture.local(0, "i");
            let selected = fixture.local(0, "take");
            for (condition_id, expected) in [
                (condition.expression(), BinaryOperator::Less),
                (transfer_condition, BinaryOperator::Equal),
            ] {
                let Expression::Binary { operator, left, .. } =
                    ast.expressions().get(condition_id).unwrap().payload()
                else {
                    panic!("actual authored scalar comparison")
                };
                assert_eq!(*operator, expected);
                source_ref(*left, loop_counter);
            }
            source_ref(*split_condition, selected);
            for condition_id in [condition.expression(), transfer_condition, *split_condition] {
                let id = UnitExpressionId::new(unit, condition_id);
                assert_eq!(
                    ty.expression_type(id),
                    ty.types().builtin(BuiltinType::Boolean)
                );
                assert_eq!(ty.expression_falls_through(id), Some(true));
            }
            let identity = GuardIdentity {
                loop_condition: condition,
                split,
                transfer: UnitExpressionId::new(unit, transfer),
                condition: UnitExpressionId::new(unit, transfer_condition),
                arm: UnitStatementId::new(unit, transfer_arm),
                jump,
            };
            let roots = [
                ("older", r#"Guard("drop older")"#),
                ("younger", r#"Guard("drop younger")"#),
                ("item", r#"Guard("drop ${i}")"#),
            ]
            .map(|(name, form)| {
                let formed = qualify(form);
                let root = lexical_root(&fixture, name, formed.expression());
                let resource = ty.construction(formed).unwrap().result_type();
                assert_eq!(ty.symbol_type(root), Some(resource));
                assert_eq!(ty.is_resource_type(resource), Some(true));
                root
            });
            assert!(roots[0] != roots[1] && roots[0] != roots[2] && roots[1] != roots[2]);
            let inputs = fixture.inputs();
            let final_types = crate::type_checking::complete_compilation_unit_types(
                &fixture.sources,
                &inputs,
                &fixture.names,
                &fixture.environment,
                ty,
            )
            .unwrap()
            .to_owned_receipt();
            let (result, trace) = observe(
                Trace {
                    source: node.span().source_id(),
                    roots,
                    identity,
                    gates: Vec::new(),
                    watches: Vec::new(),
                    finished: Vec::new(),
                },
                || {
                    crate::ownership_checking::check_with_mixed_loop_cleanup(
                        &fixture.sources,
                        &inputs,
                        &fixture.names,
                        &fixture.environment,
                        &fixture.typed,
                        &final_types,
                    )
                },
            );
            let (owned, proof) = result.unwrap();
            println!(
                "LP01 return variant={variant} rooted={rooted} qualified split={split:?} jump={jump:?} actual trace={trace:?} published deferred={:?} drops={:?} proof={}",
                owned.deferred(),
                owned.drops(),
                proof.is_some()
            );
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let marker =
                UnitOwnershipDeferredFact::new(split, OwnershipDeferredReason::ResourceLifetime);
            let [raw] = trace.finished.as_slice() else {
                panic!("one actual completed planner")
            };
            assert!(raw.deferred.contains(&marker));
            // All recorded rows are original named drops for the qualified
            // roots. Compare the sealed receipt to this actual row stream;
            // the raw observation alone has no conditional cleanup authority.
            assert!(raw.drops.iter().all(|row| {
                matches!(row.target(), UnitDropTarget::Named(root) if roots.contains(&root))
                    && row.value_origin().source_id() == trace.source
            }));
            assert!(owned.deferred().contains(&marker));
            assert!(owned.clone().validate().is_err());
            assert_eq!(trace.gates, [(role, false)]);
            assert_eq!(trace.watches, [true]);
            assert_eq!(raw.plans, 1);
            let proof = proof.expect("one actual sealed two-outer receipt");
            assert!(
                proof
                    .validated_plan(&fixture.typed, &final_types, &owned)
                    .is_none()
            );
            let plan = proof
                .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
                .expect("dual exit authority only through the existing exact analysis");
            let [older, younger] = plan.invariant_outers() else {
                panic!("two source-qualified invariant owners")
            };
            assert_eq!([older.symbol(), younger.symbol()], [roots[0], roots[1]]);
            assert_eq!(plan.generation.0, roots[2]);
            assert_eq!(plan.guard.3, jump);
            assert_eq!(plan.split.0, split);
            assert!(plan.actions[0].is_empty());
            let post = [younger.post_drop(), older.post_drop()];
            assert_eq!(post[0].point(), post[1].point());
            assert!(matches!(post[0].point(), UnitDropPoint::AfterStatement(_)));
            assert_eq!(post[0].target(), UnitDropTarget::Named(roots[1]));
            assert_eq!(post[1].target(), UnitDropTarget::Named(roots[0]));
            if role == TransferExit::Return {
                assert_eq!(
                    plan.transfer,
                    crate::ownership_checking::MixedLoopTransfer::Return
                );
                let actual = [
                    younger.return_drop().expect("actual younger return row"),
                    older.return_drop().expect("actual older return row"),
                ];
                assert!(
                    actual
                        .iter()
                        .all(|row| row.point() == UnitDropPoint::ControlTransfer(jump))
                );
                assert_eq!(actual[0].target(), UnitDropTarget::Named(roots[1]));
                assert_eq!(actual[1].target(), UnitDropTarget::Named(roots[0]));
                assert_eq!(plan.actions[1], actual);
                assert_eq!(raw.drops, [actual[0], actual[1], post[0], post[1]]);
                assert_eq!(owned.drops().iter().filter(|row| matches!(row.target(), UnitDropTarget::Named(id) if roots.contains(&id))).copied().collect::<Vec<_>>(), raw.drops);
            } else {
                assert_eq!(
                    plan.transfer,
                    crate::ownership_checking::MixedLoopTransfer::Continue
                );
                assert!(older.return_drop().is_none() && younger.return_drop().is_none());
                assert!(plan.actions[1].is_empty());
                assert_eq!(raw.drops, post);
            }
        }
    }
}
