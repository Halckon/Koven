//! Diagnostic only: exact lexical nested Break followed by the original
//! outer guarded Continue; no new mixed-planner authority.
use super::*;

#[derive(Debug)]
struct Jump {
    id: UnitExpressionId,
    role: TransferExit,
    scope: Option<UnitStatementId>,
    boundaries: Vec<usize>,
    live: Vec<(UnitSymbolId, usize)>,
    drops: Vec<UnitDropFact>,
}
struct JumpTrace {
    source: SourceId,
    expected: [UnitExpressionId; 2],
    observed: Vec<Jump>,
}
thread_local! {
    static JUMPS: RefCell<Option<JumpTrace>> = const { RefCell::new(None) };
}
struct JumpReset;
impl Drop for JumpReset {
    fn drop(&mut self) {
        JUMPS.with(|slot| {
            let _ = slot.take();
        });
    }
}

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn observe_actual_jump(
    planner: &DropPlanner<'_, '_>,
    id: ExpressionId,
    is_continue: bool,
    state: &ValueState,
    frontier: usize,
) {
    JUMPS.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(trace) = slot.as_mut() else {
            return;
        };
        let checker = planner.checker;
        let qualified = checker.unit_expression(id);
        if checker.parsed.source_id() != trace.source
            || checker.mixed_loop.is_none()
            || !trace.expected.contains(&qualified)
        {
            return;
        }
        trace.observed.push(Jump {
            id: qualified,
            role: if is_continue {
                TransferExit::Continue
            } else {
                TransferExit::Break
            },
            scope: planner.owner_controls.current(),
            boundaries: planner.loop_boundaries.clone(),
            live: state
                .values
                .iter()
                .map(|row| (row.symbol, row.scope_depth))
                .collect(),
            drops: planner.facts[frontier..]
                .iter()
                .map(|row| row.into_unit(checker.source_unit))
                .collect(),
        });
    });
}

const ORIGINAL: &str = include_str!(
    "../../../../../../../../conformance/refine-extended/pending/lp01_two_invariant_outer_fresh_carrier.ko"
);
const ANCHOR: &str = "        i = i + 1\n";
const INSERT: &str = "        while (i < 5) { println(\"inner\"); break }\n";

#[test]
#[ignore = "LP-X05 exact prepared nested lexical transfer and raw owner tape"]
fn lp_x05_nested_break_and_outer_continue_observe_actual_owner_tape() {
    assert_eq!(ORIGINAL.matches(ANCHOR).count(), 1);
    let text = ORIGINAL.replacen(ANCHOR, &format!("{ANCHOR}{INSERT}"), 1);
    assert_eq!(text.len(), 749);
    assert_eq!(text.replacen(INSERT, "", 1), ORIGINAL);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("lp-x05-nested-break.ko", &text, rooted);
        let unit = fixture.source(0);
        let ast = fixture.parsed[0].ast();
        let ty = fixture.typed.types();
        let qualify = |text| UnitExpressionId::new(unit, fixture.expression(0, text));
        let outer_condition = qualify("i < 4");
        let inner_condition = qualify("i < 5");
        let counter = fixture.local(0, "i");
        for condition in [outer_condition, inner_condition] {
            assert_eq!(ty.expression_falls_through(condition), Some(true));
            assert_eq!(
                ty.expression_type(condition),
                ty.types().builtin(BuiltinType::Boolean)
            );
            let Expression::Binary {
                operator: BinaryOperator::Less,
                left,
                ..
            } = ast
                .expressions()
                .get(condition.expression())
                .unwrap()
                .payload()
            else {
                panic!("real runtime scalar loop predicate");
            };
            let span = ast.expressions().get(*left).unwrap().span();
            let [reference] = fixture.names.names().references_at(unit, span) else {
                panic!("unique real loop operand reference");
            };
            assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(counter));
        }
        let split = qualify(r#"if (take) { sink(item) } else { println("retain") }"#);
        let transfer = qualify(r#"if (i == 3) { println("jump"); continue }"#);
        let guard = qualify("i == 3");
        let inner_jump = qualify("break");
        let outer_jump = qualify("continue");
        for (jump, is_continue) in [(inner_jump, false), (outer_jump, true)] {
            assert_eq!(ty.expression_falls_through(jump), Some(false));
            assert!(
                match ast.expressions().get(jump.expression()).unwrap().payload() {
                    Expression::Break { .. } => !is_continue,
                    Expression::Continue { .. } => is_continue,
                    _ => false,
                }
            );
        }
        let loop_site = |condition: UnitExpressionId| {
            let [(site, body)] = ast
                .statements()
                .iter()
                .filter_map(|(id, row)| {
                    let Statement::While {
                        condition: actual,
                        body,
                        ..
                    } = row.payload()
                    else {
                        return None;
                    };
                    (*actual == condition.expression()).then_some((id, *body))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique authored while");
            };
            (site, body)
        };
        let (outer, outer_body) = loop_site(outer_condition);
        let (inner, inner_body) = loop_site(inner_condition);
        let elements = |scope| match ast.statements().get(scope).unwrap().payload() {
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                elements.as_slice()
            }
            _ => panic!("actual lexical body"),
        };
        let expression = |stmt| match ast.statements().get(stmt).unwrap().payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let outer_rows = elements(outer_body);
        assert!(outer_rows.contains(&inner));
        assert_eq!(
            expression(*elements(inner_body).last().unwrap()),
            Some(inner_jump.expression())
        );
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = ast
            .expressions()
            .get(transfer.expression())
            .unwrap()
            .payload()
        else {
            panic!("original outer guard");
        };
        assert_eq!(*condition, guard.expression());
        assert_eq!(
            expression(*elements(*then_branch).last().unwrap()),
            Some(outer_jump.expression())
        );
        let inner_index = outer_rows.iter().position(|&row| row == inner).unwrap();
        assert_eq!(
            expression(outer_rows[inner_index + 1]),
            Some(transfer.expression())
        );
        assert_ne!(outer, inner);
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
        let identity = GuardIdentity {
            loop_condition: outer_condition,
            split,
            transfer,
            condition: guard,
            arm: UnitStatementId::new(unit, *then_branch),
            jump: outer_jump,
        };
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
        let source = fixture.parsed[0].source_id();
        JUMPS.with(|slot| {
            assert!(
                slot.replace(Some(JumpTrace {
                    source,
                    expected: [inner_jump, outer_jump],
                    observed: Vec::new()
                }))
                .is_none()
            )
        });
        let _reset = JumpReset;
        let (result, trace) = observe(
            Trace {
                source,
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
        let jumps = JUMPS.with(|slot| slot.take().unwrap().observed);
        println!(
            "LP-X05 rooted={rooted} source={source:?} outer={outer:?} inner={inner:?} roots={roots:?} source_text={text:?} raw={trace:?} jumps={jumps:?} diagnostics={:?} deferred={:?} published_drops={:?} receipt_present={}",
            owned.diagnostics(),
            owned.deferred(),
            owned.drops(),
            proof.is_some()
        );
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let marker =
            UnitOwnershipDeferredFact::new(split, OwnershipDeferredReason::ResourceLifetime);
        assert_eq!(owned.deferred(), &[marker]);
        assert!(owned.clone().validate().is_err());
        assert_eq!(trace.gates, [(TransferExit::Continue, false)]);
        assert_eq!(trace.watches, [true]);
        let [raw] = trace.finished.as_slice() else {
            panic!("one actual source planner");
        };
        assert_eq!(raw.plans, 1);
        assert!(raw.deferred.contains(&marker));
        for jump in &jumps {
            let is_inner = jump.id == inner_jump;
            assert_eq!(
                jump.scope,
                Some(UnitStatementId::new(
                    unit,
                    if is_inner { inner } else { outer }
                ))
            );
            assert_eq!(
                jump.role,
                if is_inner {
                    TransferExit::Break
                } else {
                    TransferExit::Continue
                }
            );
            assert_eq!(jump.boundaries.len(), if is_inner { 2 } else { 1 });
            assert!(
                jump.live.iter().any(|(root, _)| *root == roots[0])
                    && jump.live.iter().any(|(root, _)| *root == roots[1])
            );
            assert!(!jump.drops.iter().any(|row|matches!(row.target(),UnitDropTarget::Named(root) if root==roots[0]||root==roots[1]||(is_inner&&root==roots[2]))));
        }
        let proof = proof.expect("actual LP-X05 scoped receipt");
        assert!(proof.matches_ownership(&owned));
        assert!(
            proof
                .validated_plan(&fixture.typed, &final_types, &owned)
                .is_none()
        );
        {
            let plan = proof
                .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
                .expect("actual scoped proof must validate");
            assert_eq!(plan.loop_scope.0, UnitStatementId::new(unit, outer));
            assert_eq!(plan.guard.3, outer_jump);
            assert_eq!(
                plan.transfer,
                crate::ownership_checking::MixedLoopTransfer::Continue
            );
            assert_eq!(
                plan.invariant_outers()
                    .iter()
                    .map(|row| row.symbol())
                    .collect::<Vec<_>>(),
                roots[..2]
            );
            let nested = plan
                .nested_break()
                .expect("actual nested lexical break receipt");
            assert_eq!(
                nested.loop_scope(),
                (
                    UnitStatementId::new(unit, inner),
                    inner_condition,
                    UnitStatementId::new(unit, inner_body)
                )
            );
            assert_eq!(nested.body_sites().1, inner_jump);
            assert_eq!(nested.counter(), counter);
            assert_eq!(plan.actions, [Vec::new(), Vec::new()]);
            assert!(
                jumps.iter().any(|row| row.id == inner_jump)
                    && jumps.iter().any(|row| row.id == outer_jump)
            );
            let [older, younger] = plan.invariant_outers() else {
                panic!("exact two invariant roots");
            };
            assert_eq!(raw.drops, [younger.post_drop(), older.post_drop()]);
            assert_eq!(owned.drops().iter().filter(|row|matches!(row.target(),UnitDropTarget::Named(root) if roots.contains(&root))).copied().collect::<Vec<_>>(),raw.drops);
        }
    }
}

#[test]
fn lp_x05_refuses_wider_inner_scope_and_preserves_moved_owner_diagnostic() {
    let original = ORIGINAL.replacen(ANCHOR, &format!("{ANCHOR}{INSERT}"), 1);
    for (old, new, diagnostic) in [
        (
            "    var take = false",
            "    var j = 0; var take = false",
            None,
        ),
        ("while (i < 5)", "while (i == 5)", None),
        (
            "println(\"inner\"); break",
            "println(\"inner\"); continue",
            None,
        ),
        (
            "println(\"inner\"); break",
            "println(\"inner\"); return",
            None,
        ),
        (
            "println(\"inner\"); break",
            "val extra = Guard(\"extra\"); break",
            None,
        ),
        ("println(\"inner\"); break", "show(older); break", None),
        ("println(\"inner\"); break", "i = i + 1; break", None),
        ("sink(item) }", "sink(item); show(item) }", Some("L0131")),
    ] {
        assert_eq!(original.matches(old).count(), 1);
        let mut text = original.replacen(old, new, 1);
        if new.contains("var j") {
            // A same-typed but distinct actual storage root is not the outer counter.
            text = text.replacen("while (i < 5)", "while (j < 5)", 1);
        }
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("lp-x05-refusal.ko", &text, rooted);
            let inputs = fixture.inputs();
            let final_types = crate::type_checking::complete_compilation_unit_types(
                &fixture.sources,
                &inputs,
                &fixture.names,
                &fixture.environment,
                fixture.typed.types(),
            )
            .unwrap()
            .to_owned_receipt();
            let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
                &fixture.sources,
                &inputs,
                &fixture.names,
                &fixture.environment,
                &fixture.typed,
                &final_types,
            )
            .unwrap();
            assert!(proof.as_ref().is_none_or(|proof| {
                proof
                    .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
                    .is_some_and(|plan| plan.nested_break().is_none())
            }));
            if let Some(code) = diagnostic {
                assert!(
                    owned
                        .diagnostics()
                        .iter()
                        .any(|row| row.code().to_string() == code),
                    "{:?}",
                    owned.diagnostics()
                );
            } else {
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            }
        }
    }
}
