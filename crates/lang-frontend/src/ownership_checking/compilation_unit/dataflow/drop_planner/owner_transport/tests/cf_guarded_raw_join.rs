//! Read the actual prepublication joins of the already refused CF guarded
//! three-source probe. This is diagnostic evidence, not an admission receipt.
use super::super::super::{
    c1_raw_join_probe::{self, Phase, Row},
    model::OwnedValue,
    partial_resource::observe_normal_resource_move,
};
use super::*;
use crate::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{OwnershipDeferredReason, UnitDropPoint, UnitDropTarget},
    parser::Expression,
    source::Span,
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitCallableTarget},
};

const INNER: &str = "if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) }";
const OUTER: &str =
    "if (enabled) { if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) } }";

fn original() -> (String, &'static str, &'static str) {
    // Read the exact public Project probe's original raw fixture, then apply
    // precisely the same split-sinks and guarded caller transformations.
    let cli = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/project_cli/complementary_resource_project.rs"
    ));
    let raw = |text: &'static str| {
        text.split_once("r#\"")
            .unwrap()
            .1
            .split_once("\"#")
            .unwrap()
            .0
    };
    let main = raw(cli.split_once("const MAIN_SOURCE: &str =").unwrap().1);
    let sink = "fun sink(own item: Guard): Unit { println(\"consume\") }\n";
    assert_eq!(main.matches(sink).count(), 1);
    let main = main
        .replace(sink, "")
        .replace("sink(first)", "sinkFirst(first)")
        .replace("sink(second)", "sinkSecond(second)");
    let signature = "fun work(takeFirst: Boolean): Unit";
    let calls = "work(false)\n    work(true)";
    for exact in [signature, INNER, calls] {
        assert_eq!(main.matches(exact).count(), 1);
    }
    let main = main
        .replacen(signature, "fun work(enabled: Boolean, takeFirst: Boolean): Unit", 1)
        .replacen(INNER, OUTER, 1)
        .replacen(calls, "work(false, false)\n    work(false, true)\n    work(true, false)\n    work(true, true)", 1);
    let siblings = cli.split_once("fn write_split_sink_sources(").unwrap().1;
    let first = raw(siblings);
    let second = raw(siblings.split_once("\"#,").unwrap().1);
    assert_eq!((main.len(), first.len(), second.len()), (451, 63, 65));
    (main, first, second)
}

fn same_retained(a: &OwnedValue, b: &OwnedValue) {
    // OwnedValue's normal PartialEq intentionally omits indexed_generation.
    // Check the actual optional generation token only within this traversal.
    assert_eq!(a, b);
    match (&a.indexed_generation, &b.indexed_generation) {
        (None, None) => {}
        (Some(a), Some(b)) => assert!(std::sync::Arc::ptr_eq(a, b)),
        _ => panic!("unexpected generation change outside a real merge"),
    }
}

fn retained(row: &Row, branch: usize, symbol: UnitSymbolId, declaration: Span) -> &OwnedValue {
    let owner = row.owners[branch]
        .as_ref()
        .expect("actual retained source root");
    assert_eq!(owner.symbol, symbol);
    assert_eq!(owner.declaration, declaration);
    assert_eq!(owner.origin, declaration);
    owner
}

#[test]
fn guarded_complementary_split_sinks_report_actual_raw_owner_joins() {
    let (caller, sink_first, sink_second) = original();
    let fixture = Fixture::new(&[
        ("Main.ko", caller.as_str()),
        ("SinkFirst.ko", sink_first),
        ("SinkSecond.ko", sink_second),
    ]);
    for (index, (path, text)) in [
        ("Main.ko", caller.as_str()),
        ("SinkFirst.ko", sink_first),
        ("SinkSecond.ko", sink_second),
    ]
    .into_iter()
    .enumerate()
    {
        let source = fixture.parsed[index].source_id();
        assert_eq!(fixture.sources.source_name(source), Ok(path));
        assert_eq!(fixture.sources.source_text(source), Ok(text));
    }
    let source = fixture.source(0);
    assert_ne!(source, fixture.source(1));
    assert_ne!(source, fixture.source(2));
    assert_ne!(fixture.source(1), fixture.source(2));
    assert_eq!(fixture.names.names().index().source_units().len(), 3);
    let qualify = |text| UnitExpressionId::new(source, fixture.expression(0, text));
    let inner = qualify(INNER);
    let outer = qualify(OUTER);
    let returned = qualify("return");
    assert_ne!(inner, outer);
    let ast = fixture.parsed[0].ast();
    let resolution = fixture.names.names().source_units()[source.index()].resolution();

    for (control, flag) in [(inner, "takeFirst"), (outer, "enabled")] {
        let Expression::If { condition, .. } = ast
            .expressions()
            .get(control.expression())
            .unwrap()
            .payload()
        else {
            panic!("actual authored If control")
        };
        assert_eq!(*condition, fixture.expression(0, flag));
        let span = ast.expressions().get(*condition).unwrap().span();
        let [reference] = fixture.names.names().references_at(source, span) else {
            panic!("one actual condition reference")
        };
        let symbol = fixture.symbol(0, flag);
        assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(symbol));
        assert_eq!(
            fixture.typed.types().symbol_type(symbol),
            fixture.typed.types().types().builtin(BuiltinType::Boolean)
        );
    }
    let inner_span = ast.expressions().get(inner.expression()).unwrap().span();
    let outer_span = ast.expressions().get(outer.expression()).unwrap().span();
    assert!(outer_span.start() < inner_span.start() && inner_span.end() < outer_span.end());

    let roots = [
        fixture.local(0, "first"),
        fixture.local(0, "second"),
        fixture.local(0, "sentinel"),
    ];
    assert_ne!(roots[0], roots[1]);
    assert_ne!(roots[0], roots[2]);
    assert_ne!(roots[1], roots[2]);
    let root_type = fixture.typed.types().symbol_type(roots[0]).unwrap();
    assert!(
        roots
            .iter()
            .all(|&root| fixture.typed.types().symbol_type(root) == Some(root_type))
    );
    assert_eq!(
        fixture.typed.types().is_resource_type(root_type),
        Some(true)
    );
    let calls = [qualify("sinkFirst(first)"), qualify("sinkSecond(second)")];
    let arguments = [qualify("first"), qualify("second")];
    let targets: [UnitCallableTarget; 2] = std::array::from_fn(|index| {
        let call = fixture.typed.types().call(calls[index]).unwrap();
        let [argument] = call.arguments() else {
            panic!("one mapped own argument")
        };
        assert_eq!(argument.argument_index(), 0);
        assert_eq!(argument.parameter_index(), 0);
        assert_eq!(argument.mode(), ParameterMode::Value);
        assert_eq!(argument.parameter_type(), root_type);
        assert!(call.receiver().is_none());
        let UnitCallTarget::Declaration(target) = call.target() else {
            panic!("actual direct sibling target")
        };
        let declaration = &fixture.names.names().index().declarations()[target.index()];
        assert_eq!(declaration.id(), target);
        assert_eq!(declaration.source_unit(), fixture.source(index + 1));
        assert_eq!(
            declaration.name_span().source_id(),
            fixture.parsed[index + 1].source_id()
        );
        assert_eq!(
            fixture.sources.slice(declaration.name_span()),
            Ok(["sinkFirst", "sinkSecond"][index])
        );
        let Expression::Call {
            arguments: syntax, ..
        } = ast
            .expressions()
            .get(calls[index].expression())
            .unwrap()
            .payload()
        else {
            panic!("actual source call")
        };
        let [operand] = syntax.as_slice() else {
            panic!("one actual source operand")
        };
        assert_eq!(operand.value, arguments[index].expression());
        let span = ast.expressions().get(operand.value).unwrap().span();
        let [reference] = fixture.names.names().references_at(source, span) else {
            panic!("one exact moved root")
        };
        assert_eq!(
            reference.target(),
            &UnitReferenceTarget::Symbol(roots[index])
        );
        UnitCallableTarget::Declaration(target)
    });
    assert_ne!(targets[0], targets[1]);

    let parts = fixture.prepublication_parts();
    // The existing observer records one root per actual planner traversal.
    // These three traversals of the same unchanged fixture are independent:
    // never combine their optional owner tokens into one simultaneous state.
    for (index, root) in roots.into_iter().enumerate() {
        with_fixture_checker(&fixture, &parts, false, |checker| {
            let declaration = resolution.symbols()[root.symbol().index()].span();
            assert_eq!(checker.source_unit, source);
            assert_eq!(checker.parsed.source_id(), fixture.parsed[0].source_id());
            let (analyzed, rows) = c1_raw_join_probe::observe(
                checker.parsed.source_id(),
                root,
                [inner, outer],
                || checker.run(),
            );
            let analyzed = analyzed.expect("one actual prepublication planner traversal");
            for row in &rows {
                println!("guarded-cf raw independent-traversal={index} root={root:?}: {row:?}");
            }
            println!(
                "guarded-cf recovered independent-traversal={index} root={root:?} diagnostics={:?} deferred={:?} published-drop-candidates={:?} prepared={:?}",
                checker.diagnostics,
                analyzed.deferred,
                analyzed.drops,
                analyzed
                    .prepared_partial_resources
                    .keys()
                    .collect::<Vec<_>>()
            );
            assert!(checker.diagnostics.is_empty(), "original legal source");
            let [
                n_before,
                n_merge,
                n_after,
                o_before,
                o_merge,
                o_after,
                final_row,
            ] = rows.as_slice()
            else {
                panic!("exact two reached actual joins and actual planner finish")
            };
            for (group, control) in [
                ([n_before, n_merge, n_after], inner),
                ([o_before, o_merge, o_after], outer),
            ] {
                for (row, phase) in group.into_iter().zip([
                    Phase::BeforeNullSettle,
                    Phase::BeforeMerge,
                    Phase::AfterMerge,
                ]) {
                    assert_eq!(
                        (row.control, row.phase, row.outcomes),
                        (Some(control), phase, Some((true, true)))
                    );
                    assert_eq!(
                        row.owners.len(),
                        if phase == Phase::AfterMerge { 1 } else { 2 }
                    );
                }
            }
            assert_eq!(
                (final_row.control, final_row.phase, final_row.outcomes),
                (None, Phase::Finished, None)
            );
            assert!(
                final_row.owners.is_empty(),
                "finish hook does not carry state; do not infer a retired root"
            );
            // Authenticate the actual completed Own move descriptor, directly
            // from this same checker's traversed call facts, not a spelling.
            for arm in 0..2 {
                let proof = observe_normal_resource_move(checker, calls[arm], roots[arm])
                    .expect("actual completed normal sibling own delivery");
                assert_eq!(
                    (proof.call, proof.argument, proof.root, proof.target),
                    (calls[arm], arguments[arm], roots[arm], targets[arm])
                );
                if root != roots[arm] {
                    assert!(observe_normal_resource_move(checker, calls[arm], root).is_none());
                }
            }

            for row in [n_before, n_merge, n_after, o_before, o_merge, o_after] {
                assert!(row.drops.is_empty(), "no actual caller drop at either join");
            }
            assert!(n_before.deferred.is_empty() && n_merge.deferred.is_empty());
            let [inner_marker] = n_after.deferred.as_slice() else {
                panic!("actual first unresolved inner join")
            };
            assert_eq!(
                (inner_marker.expression(), inner_marker.reason()),
                (inner, OwnershipDeferredReason::ResourceLifetime)
            );
            assert_eq!(o_before.deferred, n_after.deferred);
            assert_eq!(o_merge.deferred, n_after.deferred);
            let [retained_marker, outer_marker] = o_after.deferred.as_slice() else {
                panic!("actual second unresolved outer join")
            };
            assert_eq!(retained_marker, inner_marker);
            assert_eq!(
                (outer_marker.expression(), outer_marker.reason()),
                (outer, OwnershipDeferredReason::ResourceLifetime)
            );
            assert_eq!(final_row.deferred, o_after.deferred);
            assert!(
                analyzed.deferred.is_empty(),
                "both actual markers covered by sealed pair"
            );

            if index < 2 {
                // Each ownership record is from this traversal only. The
                // inner true arm consumes first; the inner false arm consumes
                // second. Inspect the surviving original in the other arm.
                let consumed = index;
                let retained_arm = 1 - consumed;
                assert!(n_before.owners[consumed].is_none() && n_merge.owners[consumed].is_none());
                let original = retained(n_before, retained_arm, root, declaration);
                same_retained(original, retained(n_merge, retained_arm, root, declaration));
                assert_eq!(n_after.owners, [None]);
                // Actual outer false state still holds this root, while the
                // inner ordinary merge lost its conditional transport.
                assert!(o_before.owners[0].is_none() && o_merge.owners[0].is_none());
                same_retained(original, retained(o_before, 1, root, declaration));
                same_retained(original, retained(o_merge, 1, root, declaration));
                assert_eq!(o_after.owners, [None]);
                assert!(
                    final_row.drops.is_empty(),
                    "actual raw caller tape contains no unconditional drop for this root"
                );
            } else {
                // Separately observed untouched sentinel: retained across both
                // inner and outer merges; no absent-generation reconstruction.
                let original = retained(n_before, 0, root, declaration);
                for row in [n_before, n_merge] {
                    for branch in 0..2 {
                        same_retained(original, retained(row, branch, root, declaration));
                    }
                }
                let after_inner = retained(n_after, 0, root, declaration);
                assert_eq!(after_inner, original);
                assert!(
                    after_inner.indexed_generation.is_none(),
                    "actual join does not retain indexed generation"
                );
                for row in [o_before, o_merge] {
                    same_retained(after_inner, retained(row, 0, root, declaration));
                    same_retained(original, retained(row, 1, root, declaration));
                }
                let after_outer = retained(o_after, 0, root, declaration);
                assert_eq!(after_outer, original);
                assert!(after_outer.indexed_generation.is_none());
                let [drop] = final_row.drops.as_slice() else {
                    panic!("actual sole raw sentinel retirement at work's authored return")
                };
                assert_eq!(drop.target(), UnitDropTarget::Named(root));
                assert_eq!(drop.point(), UnitDropPoint::ControlTransfer(returned));
                assert_eq!(drop.value_origin(), declaration);
            }
            // The two raw markers and original sentinel row are still real.
            // A single jointly observed receipt, not these independent root
            // diagnostics, is what now authorizes the prepared view.
            assert_eq!(analyzed.prepared_partial_resources.len(), 1);
            let receipt = analyzed
                .prepared_partial_resources
                .get(&inner)
                .expect("actual guarded pair");
            let guard = receipt
                .guarded_complementary()
                .expect("closed additional outer guard");
            assert_eq!(guard.outer(), outer);
            assert_eq!(guard.roots(), [roots[0], roots[2], roots[1]]);
            assert_eq!(receipt.returned(), returned);
            assert_eq!(receipt.root(), roots[0]);
            assert_eq!(receipt.call(), calls[0]);
            assert_eq!(receipt.callee(), targets[0]);
            let column = receipt.additional_column().unwrap();
            assert_eq!(column.root(), roots[1]);
            assert_eq!(column.call(), calls[1]);
            assert_eq!(column.callee(), targets[1]);
            assert!(column.consumes_on_opposite_arm());
            let drop = receipt.ordinary().unwrap();
            assert_eq!(drop.target(), UnitDropTarget::Named(roots[2]));
            assert_eq!(drop.point(), UnitDropPoint::ControlTransfer(returned));
            let actual = analyzed
                .drops
                .iter()
                .filter(|row| row.point() == drop.point())
                .copied()
                .collect::<Vec<_>>();
            assert_eq!(actual, [drop]);
            assert!(analyzed.prepared_loop_resources.is_empty());
            assert!(analyzed.when_observation.is_none());
            assert!(analyzed.nullable_lexical_resource.is_none());
        });
    }
    let owned = fixture.shared();
    assert!(owned.diagnostics().is_empty());
    assert_eq!(owned.deferred().len(), 2);
    assert!(owned.clone().validate().is_err());
    let callers = owned
        .checked_partial_resource_callers(&fixture.typed)
        .expect("actual sealed guarded caller");
    assert_eq!(callers.len(), 1);
    let receipt = *callers.values().next().unwrap();
    let guarded = receipt.guarded_complementary().unwrap();
    assert_eq!(receipt.control(), inner);
    assert_eq!(guarded.outer(), outer);
    let inputs = fixture.inputs();
    let view = crate::ownership_checking::prepared_resource_refine_view(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        &fixture.typed,
        &owned,
    )
    .unwrap()
    .expect("actual prepared view");
    assert_eq!(view.callers(), &callers);
    // Corrupt the actual published product, not an invented positive.
    // Other drop points used to be missed by the per-return queue check.
    let sentinel = receipt.ordinary().unwrap();
    for (root, origin) in guarded.roots().into_iter().zip(guarded.origins()) {
        let mut refused = owned.clone();
        refused
            .drops
            .push(crate::ownership_checking::UnitDropFact::new(
                UnitDropPoint::BranchExit {
                    control: outer,
                    branch: 1,
                },
                UnitDropTarget::Named(root),
                origin,
            ));
        assert!(
            refused
                .checked_partial_resource_callers(&fixture.typed)
                .is_none()
        );
        assert!(refused.validate().is_err());
    }
    let mut duplicate = owned.clone();
    duplicate.drops.push(sentinel);
    assert!(
        duplicate
            .checked_partial_resource_callers(&fixture.typed)
            .is_none()
    );
    assert!(duplicate.validate().is_err());
    // Same actual call/argument and source, injected conflicting Shared
    // root loan instead of the checked Move; cannot cross prepared intake.
    for root in guarded.roots() {
        let mut refused = owned.clone();
        let arg = arguments[0];
        let arg_span = ast.expressions().get(arg.expression()).unwrap().span();
        let call_span = ast.expressions().get(calls[0].expression()).unwrap().span();
        refused
            .loans
            .push(crate::ownership_checking::UnitLoanFact::new(
                calls[0],
                arg,
                crate::ownership_checking::UnitLoanTarget::Place(
                    crate::ownership_checking::UnitOwnershipPlace::new(root, Vec::new()),
                ),
                crate::ownership_checking::LoanKind::Shared,
                arg_span,
                call_span,
                None,
            ));
        assert!(
            refused
                .checked_partial_resource_callers(&fixture.typed)
                .is_none()
        );
        assert!(refused.validate().is_err());
    }
    for corruption in 0..4 {
        let parts = fixture.prepublication_parts();
        let mut flow = fixture.dataflow(&parts);
        let receipt = flow
            .prepared_partial_resources
            .get_mut(&inner)
            .expect("actual sealed original");
        let row = receipt.guarded.as_mut().unwrap();
        match corruption {
            0 => row.selectors.swap(0, 1), // handled in source authorization below, not just type
            1 => row.roots.swap(0, 2),
            2 => row.formations.swap(0, 1),
            3 => {
                row.outer_marker =
                    UnitOwnershipDeferredFact::new(inner, OwnershipDeferredReason::ResourceLifetime)
            }
            _ => unreachable!(),
        }
        // Selector/formation source mapping requires actual source-authenticated handoff.
        let refused = fixture.publish(parts, flow);
        let inputs = fixture.inputs();
        assert!(
            crate::ownership_checking::prepared_resource_refine_view(
                &fixture.sources,
                &inputs,
                &fixture.names,
                &fixture.environment,
                &fixture.typed,
                &refused
            )
            .unwrap()
            .is_none()
        );
        assert!(refused.validate().is_err());
    }
}
