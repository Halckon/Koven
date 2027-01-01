//! SPEC-0045 intrinsic `Rc<T>` shared-owner 所有权集成测试。

use lang_frontend::{
    diagnostic::Diagnostic,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        CompilationUnitOwnership, ConstructionRootKind, LoanKind, RcOwnershipEffectKind,
        UnitLoanTarget, check_compilation_unit_ownership,
    },
    source::SourceMap,
    type_checking::{
        UnitConstructionTarget, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

use parser_test_assertions::parse_file_twice;

// Keep two independently analyzed entry forms. A second call reparses the exact
// source and repeats each same entry, rather than treating cross-entry equality
// as the original repeated-analysis stability witness.
fn checked(text: &str) -> Vec<(usize, CompilationUnitOwnership)> {
    let mut sources = SourceMap::new();
    let source = sources.add_source("ownership-rc.ko", text).expect("source");
    let parsed = parse_file_twice(&sources, source, "Rc ownership source");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let (environment, types) = standard_environments();
    let mut observations = Vec::new();
    for input in [
        SourceUnitInput::new("root", "ownership-rc.ko", source, &parsed),
        SourceUnitInput::memory_document(source, &parsed),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).expect("index");
        assert!(index.diagnostics().is_empty(), "{:?}", index.diagnostics());
        let names =
            resolve_compilation_unit_names(&sources, &inputs, &index, &environment).expect("names");
        assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
        let names = names.validate().expect("valid names");
        let [indexed] = names.names().index().source_units() else {
            panic!("one source")
        };
        assert_eq!(indexed.source_id(), source);
        let unit = indexed.id();
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).expect("types");
        assert!(raw.diagnostics().is_empty(), "{:?}", raw.diagnostics());
        let complete = complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw)
            .expect("complete original types");
        assert!(complete.is_same_analysis(&raw));
        let operations = raw.rc_operations().len();
        let typed = raw.validate().expect("valid types");
        let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
            .expect("ownership");
        assert!(owned.is_compatible_with(&typed));
        for effect in owned.rc_effects() {
            assert_eq!(effect.expression().source_unit(), unit);
            assert_eq!(effect.receiver().source_unit(), unit);
            let operation = typed
                .types()
                .rc_operation(effect.expression())
                .expect("same typed Rc operation");
            assert_eq!(effect.receiver(), operation.receiver());
            assert_eq!(effect.payload_type(), operation.payload_type());
        }
        observations.push((operations, owned));
    }
    assert_eq!(observations.len(), 2);
    observations
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code().to_string())
        .collect()
}

#[test]
fn share_preserves_owner_and_payload_reads_publish_stable_effects_and_loans() {
    let text = "class Resource {}
                fun inspect(resource: Resource): Unit {}
                fun valid(own input: Resource): Unit {
                    val first = Rc(input)
                    val second = first.share()
                    val third = first.share()
                    val inspected = inspect(first.value)
                    val numbers = Rc(1)
                    val copied = numbers.value
                    val moved = second
                }";
    let first = checked(text);
    let repeated = checked(text);
    for ((operations, owned), (_, repeated)) in first.iter().zip(&repeated) {
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert_eq!(owned.rc_effects(), repeated.rc_effects());
        assert_eq!(owned.rc_effects().len(), 4);
        assert_eq!(
            owned
                .rc_effects()
                .iter()
                .filter(|effect| effect.kind() == RcOwnershipEffectKind::Retain)
                .count(),
            2
        );
        assert_eq!(
            owned
                .rc_effects()
                .iter()
                .filter(|effect| effect.kind() == RcOwnershipEffectKind::BorrowPayload)
                .count(),
            2
        );
        let rc_roots = owned
            .construction_plans()
            .iter()
            .filter(|plan| plan.target() == UnitConstructionTarget::IntrinsicRc)
            .collect::<Vec<_>>();
        assert_eq!(rc_roots.len(), 2);
        assert!(rc_roots.iter().all(|plan| {
            plan.root_obligation()
                .is_some_and(|root| root.kind() == ConstructionRootKind::SharedOwner)
        }));
        assert_eq!(owned.loans().len(), 1);
        assert_eq!(owned.loans()[0].kind(), LoanKind::Shared);
        assert!(matches!(
            owned.loans()[0].target(),
            UnitLoanTarget::Place(_)
        ));
        assert_eq!(*operations, owned.rc_effects().len());
        assert!(owned.deferred().is_empty());
        assert!(owned.clone().validate().is_ok());
    }
}

#[test]
fn move_only_payload_cannot_be_extracted_from_rc() {
    let text = "class Resource {}
                fun invalid(own input: Resource): Unit {
                    val owner = Rc(input)
                    val extracted = owner.value
                }";
    for (_, owned) in checked(text) {
        assert_eq!(codes(owned.diagnostics()), ["L0132"]);
        assert!(owned.rc_effects().is_empty());
        assert!(owned.construction_plans().is_empty());
        assert!(owned.drops().is_empty());
    }
}

#[test]
fn moved_rc_cannot_be_shared_again() {
    let text = "class Resource {}
                fun invalid(own input: Resource): Unit {
                    val owner = Rc(input)
                    val moved = owner
                    val shared = owner.share()
                }";
    for (_, owned) in checked(text) {
        assert_eq!(codes(owned.diagnostics()), ["L0131"]);
        assert!(owned.rc_effects().is_empty());
    }
}

#[test]
fn rc_payload_is_not_an_inout_place() {
    let text = "class Resource {}
                fun mutate(inout resource: Resource): Unit {}
                fun invalid(own input: Resource): Unit {
                    val owner = Rc(input)
                    val changed = mutate(&owner.value)
                }";
    for (_, owned) in checked(text) {
        assert_eq!(codes(owned.diagnostics()), ["L0134"]);
        assert!(owned.rc_effects().is_empty());
    }
}

// SPEC-0392 supplies the previously missing backing-owner transport. These
// original sources now witness expanded support, not equivalent diagnostics.
fn assert_nested_rc_facts(operations: usize, owned: &CompilationUnitOwnership, retains: usize) {
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert_eq!(owned.rc_effects().len(), operations);
    assert_eq!(
        owned
            .rc_effects()
            .iter()
            .filter(|effect| effect.kind() == RcOwnershipEffectKind::Retain)
            .count(),
        retains
    );
    assert_eq!(
        owned
            .rc_effects()
            .iter()
            .filter(|effect| effect.kind() == RcOwnershipEffectKind::BorrowPayload)
            .count(),
        2
    );
    let roots = owned
        .construction_plans()
        .iter()
        .filter(|plan| plan.target() == UnitConstructionTarget::IntrinsicRc)
        .collect::<Vec<_>>();
    assert_eq!(roots.len(), 2);
    for plan in roots {
        let root = plan
            .root_obligation()
            .expect("completed Rc construction retains its root obligation");
        assert_eq!(root.kind(), ConstructionRootKind::SharedOwner);
        assert_eq!(root.construction(), plan.construction());
    }
    assert!(owned.deferred().is_empty());
    assert!(owned.clone().validate().is_ok());
}

#[test]
fn nested_rc_payload_share_preserves_effects_and_owner_roots() {
    for receiver in ["outer.value", "(outer.value)", "((outer.value))"] {
        for prefix in ["", "val retained = outer.share()"] {
            let call = format!("{receiver}.share()");
            let text = format!(
                "fun run(): Int {{
                val outer = Rc(Rc(7))
                {prefix}
                val shared = {call}
                return shared.value
            }}"
            );
            for (operations, owned) in checked(&text) {
                assert_eq!(operations, if prefix.is_empty() { 3 } else { 4 });
                assert_nested_rc_facts(operations, &owned, if prefix.is_empty() { 1 } else { 2 });
            }
        }
    }
}

#[test]
fn nested_rc_copyable_payload_read_preserves_effects_and_owner_roots() {
    for (ty, value) in [("Int", "7"), ("Boolean", "true")] {
        for receiver in ["outer.value", "(outer.value)", "((outer.value))"] {
            for prefix in ["", "val retained = outer.share()"] {
                let read = format!("{receiver}.value");
                let text = format!(
                    "fun run(): {ty} {{
                    val outer = Rc(Rc({value}))
                    {prefix}
                    return {read}
                }}"
                );
                for (operations, owned) in checked(&text) {
                    assert_eq!(operations, if prefix.is_empty() { 2 } else { 3 });
                    assert_nested_rc_facts(operations, &owned, usize::from(!prefix.is_empty()));
                }
            }
        }
    }
}

#[test]
fn nested_rc_copyable_payload_read_preserves_moved_owner_diagnostic() {
    let text = "fun run(): Int {
        val outer = Rc(Rc(7))
        val moved = outer
        return outer.value.value
    }";
    for (_, owned) in checked(text) {
        assert_eq!(codes(owned.diagnostics()), ["L0131"]);
        assert!(owned.rc_effects().is_empty());
        assert!(owned.loans().is_empty());
        assert!(owned.drops().is_empty());
        assert!(owned.clone().validate().is_err());
    }
}

#[test]
fn move_only_nullable_field_of_rc_payload_cannot_be_moved_by_elvis() {
    for expr in ["owner.value.s", "(owner.value).s", "owner.value.nested.s"] {
        let text = format!(
            "class Inner(val s: String?)
            class Payload(val s: String?, val nested: Inner)
            fun run(): String {{
                val owner = Rc(Payload(\"hi\", Inner(\"lo\")))
                return {expr} ?: \"none\"
            }}"
        );
        for (_, owned) in checked(&text) {
            assert_eq!(codes(owned.diagnostics()), ["L0132"], "{expr}");
            assert!(owned.clone().validate().is_err(), "{expr}");
        }
    }
    let moved = r#"class Payload(val s: String?)
        fun run(): String {
            val owner = Rc(Payload("hi"))
            val taken = owner
            return owner.value.s ?: "none"
        }"#;
    for (_, owned) in checked(moved) {
        assert_eq!(codes(owned.diagnostics()), ["L0131"]);
        assert!(owned.clone().validate().is_err());
    }
}
