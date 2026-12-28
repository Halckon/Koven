//! The exact CF-X01 authored false-arm case: the print temporary retires
//! before the local resource. Check real planner rows and sealed handoff.
use super::*;
use crate::ownership_checking::{CompilationUnitOwnership, UnitDropFact};

#[test]
fn guarded_false_local_seals_actual_ordered_temporary_and_lexical_cleanup() {
    let (original, first, second) = original();
    let cli = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/project_cli/complementary_resource_project.rs"
    ));
    let suffix = cli
        .split_once("const RESOURCE_FALSE: &str = \"")
        .unwrap()
        .1
        .split_once("\";")
        .unwrap()
        .0
        .replace("\\\"", "\"");
    let outer_text = format!("{OUTER}{suffix}");
    let caller = original.replacen(OUTER, &outer_text, 1);
    let fixture = Fixture::new(&[
        ("Main.ko", caller.as_str()),
        ("SinkFirst.ko", first),
        ("SinkSecond.ko", second),
    ]);
    let source = fixture.source(0);
    let qualify = |text| UnitExpressionId::new(source, fixture.expression(0, text));
    let inner = qualify(INNER);
    let outer = qualify(&outer_text);
    let print = qualify(r#"println("disabled")"#);
    let argument = qualify(r#""disabled""#);
    let formation = qualify(r#"Guard("branch")"#);
    let root = fixture.local(0, "branch");
    let ast = fixture.parsed[0].ast();
    let symbol = &fixture.names.names().source_units()[source.index()]
        .resolution()
        .symbols()[root.symbol().index()];
    let origin = symbol.span();
    assert_eq!(fixture.sources.slice(origin), Ok("branch"));
    let Expression::If {
        else_branch: Some(arm),
        ..
    } = ast.expressions().get(outer.expression()).unwrap().payload()
    else {
        panic!("actual authored false arm")
    };
    let arm = UnitStatementId::new(source, *arm);
    let temp = UnitDropTarget::Temporary(argument);
    let named = UnitDropTarget::Named(root);
    let expected = [
        UnitDropFact::new(
            UnitDropPoint::CallReturn(print),
            temp,
            ast.expressions().get(argument.expression()).unwrap().span(),
        ),
        UnitDropFact::new(UnitDropPoint::AfterStatement(arm), named, origin),
    ];
    let relevant = |row: &UnitDropFact| {
        row.target() == temp
            || row.target() == named
            || row.point() == expected[0].point()
            || row.point() == expected[1].point()
    };
    let markers = [inner, outer]
        .map(|id| UnitOwnershipDeferredFact::new(id, OwnershipDeferredReason::ResourceLifetime));
    let parts = fixture.prepublication_parts();
    with_fixture_checker(&fixture, &parts, false, |checker| {
        let (actual, observed) =
            c1_raw_join_probe::observe(checker.parsed.source_id(), root, [inner, outer], || {
                checker.run()
            });
        let actual = actual.unwrap();
        let [inner_merge, outer_merge] = observed
            .iter()
            .filter(|row| row.phase == Phase::AfterMerge)
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual two merge observations in the same traversal");
        };
        assert_eq!(inner_merge.control, Some(inner));
        assert_eq!(inner_merge.deferred, markers[..1]);
        assert_eq!(outer_merge.control, Some(outer));
        assert_eq!(outer_merge.deferred, markers);
        assert!(checker.diagnostics.is_empty());
        assert!(checker.formed_owned_locals.contains(&root));
        assert_eq!(
            actual
                .drops
                .iter()
                .filter(|row| relevant(row))
                .copied()
                .collect::<Vec<_>>(),
            expected
        );
        // The planner's complete, exact receipt matches both raw join
        // markers before returning the normal checked facts. Public
        // ownership restores the receipt markers for prepared-only intake.
        assert!(actual.deferred.is_empty());
        assert_eq!(actual.prepared_partial_resources.len(), 1);
        let receipt = actual.prepared_partial_resources.get(&inner).unwrap();
        assert_eq!(receipt.markers().collect::<Vec<_>>(), markers);
        let guard = receipt.guarded_complementary().unwrap();
        assert_eq!(guard.outer(), outer);
        assert_eq!(guard.false_arm(), Some(arm));
        assert_eq!(guard.false_local(), Some((root, formation, origin, print)));
        println!(
            "actual CF-X01 raw cleanup={:?} unresolved={:?} sealed markers={:?} receipt={:?}",
            expected, actual.deferred, markers, guard
        );
    });
    let owned = fixture.shared();
    assert!(owned.diagnostics().is_empty());
    assert_eq!(owned.deferred(), markers);
    assert!(
        owned.clone().validate().is_err(),
        "prepared route is not ordinary ownership admission"
    );
    let inputs = fixture.inputs();
    let view = |product: &CompilationUnitOwnership| {
        crate::ownership_checking::prepared_resource_refine_view(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            product,
        )
        .unwrap()
        .is_some()
    };
    assert!(view(&owned));
    let [print_index, local_index] = owned
        .drops()
        .iter()
        .enumerate()
        .filter_map(|(i, row)| relevant(row).then_some(i))
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact two actual qualified rows")
    };
    assert_eq!(
        (owned.drops()[print_index], owned.drops()[local_index]),
        (expected[0], expected[1])
    );
    // Mutate the actual source-qualified product, not manufactured success.
    for corruption in 0..9 {
        let mut refused = owned.clone();
        match corruption {
            0 => {
                refused.drops.remove(print_index);
            }
            1 => refused.drops.insert(print_index, expected[0]),
            2 => refused.drops.swap(print_index, local_index),
            3 => refused.drops[print_index] = UnitDropFact::new(expected[0].point(), temp, origin),
            4 => {
                refused.drops[print_index] =
                    UnitDropFact::new(expected[1].point(), temp, expected[0].value_origin())
            }
            5 => {
                refused.drops[print_index] = UnitDropFact::new(
                    expected[0].point(),
                    temp,
                    fixture.parsed[1]
                        .ast()
                        .items()
                        .get(fixture.parsed[1].roots()[0])
                        .unwrap()
                        .span(),
                )
            }
            6 => refused.drops.insert(
                local_index,
                UnitDropFact::new(expected[1].point(), temp, expected[0].value_origin()),
            ),
            7 => refused.drops[print_index] = expected[0].with_conditional_temporary(true),
            8 => {
                // A different target *and* point in the false arm must not
                // disappear when only the two expected targets are selected.
                let ctor_arg = qualify(r#""branch""#);
                let arg_span = ast.expressions().get(ctor_arg.expression()).unwrap().span();
                refused.drops.insert(
                    print_index,
                    UnitDropFact::new(
                        UnitDropPoint::AfterExpression(formation),
                        UnitDropTarget::Temporary(ctor_arg),
                        arg_span,
                    ),
                );
            }
            _ => unreachable!(),
        }
        assert!(!view(&refused), "false-arm cleanup corruption {corruption}");
    }
    // An additional real effect is outside the exact approved two-statement arm.
    let changed = caller.replace(
        r#"println("disabled")"#,
        r#"println("disabled"); println("extra")"#,
    );
    assert_ne!(changed, caller);
    let unapproved = Fixture::new(&[
        ("Main.ko", changed.as_str()),
        ("SinkFirst.ko", first),
        ("SinkSecond.ko", second),
    ]);
    let product = unapproved.shared();
    assert!(product.diagnostics().is_empty());
    assert_eq!(product.deferred().len(), 2);
    assert!(
        product
            .checked_partial_resource_callers(&unapproved.typed)
            .is_none()
    );
}
