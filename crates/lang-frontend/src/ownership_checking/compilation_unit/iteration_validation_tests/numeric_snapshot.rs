//! CI-only malformed-fact controls; ordinary completion, typed and ownership gates.
use super::mutate_point;
use crate::{
    ownership_checking::{
        CompilationUnitOwnership, IterationSource, OwnershipBindingKind,
        UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
        UnitIterationOwnershipPlan, UnitIterationSourceAccess, UnitLoanTarget,
        UnitOwnershipBindingDescriptor,
    },
    type_checking::{BuiltinType, IterationProvider, ParameterMode, SequentialContainerKind},
};
use std::collections::BTreeSet;

fn assert_numeric(owned: &CompilationUnitOwnership, endpoint: BuiltinType) {
    assert!(!owned.iterations().is_empty());
    for plan in owned.iterations() {
        assert_eq!(
            plan.descriptor().provider(),
            IterationProvider::NumericRange(endpoint)
        );
        assert_eq!(plan.descriptor().delivery(), ParameterMode::Value);
        assert_eq!(plan.source_access(), UnitIterationSourceAccess::Owned);
        assert_eq!(
            plan.source_kind(),
            &IterationSource::OwnedSnapshot(plan.descriptor().source())
        );
        assert!(plan.source().is_none());
        assert!(
            plan.bindings()
                .iter()
                .all(|binding| binding.kind() == OwnershipBindingKind::Owned)
        );
    }
}

fn mutate_contract(
    owned: &mut CompilationUnitOwnership,
    change: impl Fn(&mut UnitIterationOwnershipPlan),
) {
    let statement = owned.iterations[0].descriptor().statement();
    let template = owned
        .iteration_templates
        .iter_mut()
        .find(|plan| plan.descriptor().statement() == statement)
        .unwrap();
    change(template);
    change(&mut owned.iterations[0]);
    let plan = &owned.iterations[0];
    // Equal corrupted contracts must reach numeric guards, not template mismatch.
    assert_eq!(plan.descriptor(), template.descriptor());
    assert_eq!(plan.source_kind(), template.source_kind());
    assert_eq!(plan.source_access(), template.source_access());
    assert_eq!(plan.bindings(), template.bindings());
}

fn exit_name(exit: Exit) -> &'static str {
    match exit {
        Exit::Fallthrough => "fallthrough",
        Exit::Continue(_) => "continue",
        Exit::Break(_) => "break",
        Exit::Return(_) => "return",
        Exit::Exhaustion => "exhaustion",
    }
}

#[test]
fn numeric_snapshot_source_access_and_binding_mutations_are_rejected() {
    for (range, endpoint) in [
        ("IntRange", BuiltinType::Int),
        ("LongRange", BuiltinType::Long),
    ] {
        let text = format!(
            "fun run(input: {range}, other: {range}): Unit {{ for (item in input) {{ val copy = item }}; for (other_item in other) {{}} }}"
        );
        for rooted in [false, true] {
            let fixture = super::super::formed_tests::Fixture::standard_source(
                "numeric_snapshot.ko",
                &text,
                rooted,
            );
            let valid = fixture.shared();
            assert!(valid.diagnostics().is_empty() && valid.deferred().is_empty());
            assert!(valid.clone().validate().is_ok());
            let assert_rejected = |owned: CompilationUnitOwnership, case: &str| {
                assert!(owned.diagnostics().is_empty() && owned.deferred().is_empty());
                assert!(owned.is_compatible_with(&fixture.typed));
                assert!(
                    !owned.iterations_are_valid(),
                    "{range}, rooted={rooted}, {case}"
                );
                let recovery = owned.clone().validate().expect_err(case);
                assert_eq!(*recovery, owned);
            };
            assert_eq!(valid.iterations().len(), 2);
            assert_numeric(&valid, endpoint);
            let source = valid.iterations()[0].descriptor().source();
            let replacement = valid.iterations()[1].descriptor().source();
            assert_ne!(source, replacement);

            let mut wrong_identity = valid.clone();
            mutate_contract(&mut wrong_identity, |plan| {
                plan.source = IterationSource::OwnedSnapshot(replacement)
            });
            assert_rejected(wrong_identity, "snapshot identity");

            let mut borrowed = valid.clone();
            mutate_contract(&mut borrowed, |plan| {
                plan.source = IterationSource::BorrowedSource(UnitLoanTarget::Temporary(source))
            });
            assert_rejected(borrowed, "borrowed numeric source");

            for access in [
                UnitIterationSourceAccess::Shared,
                UnitIterationSourceAccess::Exclusive,
                UnitIterationSourceAccess::Temporary,
            ] {
                let mut wrong_access = valid.clone();
                mutate_contract(&mut wrong_access, |plan| plan.source_access = access);
                assert_rejected(wrong_access, &format!("{range} source access {access:?}"));
            }

            let mut shared = valid.clone();
            mutate_contract(&mut shared, |plan| {
                let binding = plan.bindings[0];
                plan.bindings[0] = UnitOwnershipBindingDescriptor::new(
                    binding.symbol(),
                    OwnershipBindingKind::Shared,
                    binding.declaration_span(),
                );
            });
            assert_rejected(shared, "shared numeric binding");
            valid.validate().unwrap();
        }
    }
}

#[test]
fn numeric_snapshot_end_source_is_rejected_on_every_exit() {
    for (range, endpoint) in [
        ("IntRange", BuiltinType::Int),
        ("LongRange", BuiltinType::Long),
    ] {
        for rooted in [false, true] {
            let mut observed = BTreeSet::new();
            for (expected, body) in [
                ("fallthrough", "val copy = item"),
                ("continue", "continue"),
                ("break", "break"),
                ("return", "return"),
            ] {
                let text =
                    format!("fun run(input: {range}): Unit {{ for (item in input) {{ {body} }} }}");
                let fixture = super::super::formed_tests::Fixture::standard_source(
                    "numeric_snapshot.ko",
                    &text,
                    rooted,
                );
                let valid = fixture.shared();
                assert!(valid.diagnostics().is_empty() && valid.deferred().is_empty());
                assert!(valid.clone().validate().is_ok());
                assert_eq!(valid.iterations().len(), 1);
                assert_numeric(&valid, endpoint);
                let plan = &valid.iterations()[0];
                let statement = plan.descriptor().statement();
                assert!(
                    plan.exits()
                        .iter()
                        .any(|exit| exit_name(exit.kind()) == expected)
                );
                for exit in plan.exits() {
                    observed.insert(exit_name(exit.kind()));
                    assert!(!exit.actions().contains(&Action::EndSource(statement)));
                    let mut malformed = valid.clone();
                    // Keep every publication of this point equal. The required control
                    // sequence derived from the owned template must omit this source end.
                    mutate_point(&mut malformed, exit.point(), |actions| {
                        actions.push(Action::EndSource(statement))
                    });
                    let case = format!(
                        "{range} rooted={rooted} {} EndSource",
                        exit_name(exit.kind())
                    );
                    assert_eq!(malformed.iteration_templates, valid.iteration_templates);
                    assert_eq!(
                        malformed.iteration_required_exits,
                        valid.iteration_required_exits
                    );
                    assert!(malformed.diagnostics().is_empty() && malformed.deferred().is_empty());
                    assert!(malformed.is_compatible_with(&fixture.typed));
                    assert!(!malformed.iterations_are_valid(), "{case}");
                    let recovery = malformed.clone().validate().expect_err(&case);
                    assert_eq!(*recovery, malformed);
                }
            }
            assert_eq!(
                observed,
                BTreeSet::from(["fallthrough", "continue", "break", "return", "exhaustion"])
            );

            let text = format!(
                "fun run(values: Array<Int>, input: {range}): Unit {{ for (outer in values) {{ for (item in input) {{ return }} }} }}"
            );
            let fixture = super::super::formed_tests::Fixture::standard_source(
                "numeric_snapshot.ko",
                &text,
                rooted,
            );
            let nested = fixture.shared();
            assert!(nested.diagnostics().is_empty() && nested.deferred().is_empty());
            assert_eq!(nested.iterations().len(), 2);
            let numeric = nested
                .iterations()
                .iter()
                .find(|plan| {
                    plan.descriptor().provider() == IterationProvider::NumericRange(endpoint)
                })
                .unwrap();
            let borrowed = nested
                .iterations()
                .iter()
                .find(|plan| plan.source().is_some())
                .unwrap();
            assert_eq!(
                borrowed.descriptor().provider(),
                IterationProvider::Sequential(SequentialContainerKind::Array)
            );
            assert!(matches!(
                borrowed.source_kind(),
                IterationSource::BorrowedSource(_)
            ));
            assert_eq!(borrowed.descriptor().delivery(), ParameterMode::Borrow);
            assert_eq!(borrowed.source_access(), UnitIterationSourceAccess::Shared);
            let exit = numeric
                .exits()
                .iter()
                .find(|exit| matches!(exit.kind(), Exit::Return(_)))
                .unwrap();
            assert!(
                exit.actions()
                    .contains(&Action::EndSource(borrowed.descriptor().statement()))
            );
            assert!(
                !exit
                    .actions()
                    .contains(&Action::EndSource(numeric.descriptor().statement()))
            );
            assert_eq!(
                nested.iteration_cleanup_at(exit.point()),
                Some(exit.actions())
            );
            nested.validate().unwrap();
        }
    }
}
