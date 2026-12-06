use crate::machine_diagnostic_schema::{
    MACHINE_DIAGNOSTIC_SCHEMA_VERSION, MachineDetailKind, machine_detail_kind_label,
    machine_severity_label,
};

#[kani::proof]
#[kani::unwind(10)]
fn verify_cli_machine_diag_severity_injective_exhaustive() {
    let a: bool = kani::any();
    let b: bool = kani::any();
    assert_eq!(
        machine_severity_label(a).as_bytes() == machine_severity_label(b).as_bytes(),
        a == b
    );
}

#[kani::proof]
#[kani::unwind(10)]
fn verify_cli_machine_diag_detail_kind_bijection_exhaustive() {
    let kinds = [
        MachineDetailKind::Label,
        MachineDetailKind::Note,
        MachineDetailKind::Help,
    ];
    let i: usize = kani::any();
    let j: usize = kani::any();
    kani::assume(i < 3 && j < 3);
    assert_eq!(
        machine_detail_kind_label(kinds[i]).as_bytes()
            == machine_detail_kind_label(kinds[j]).as_bytes(),
        i == j
    );
}

#[kani::proof]
fn verify_cli_machine_diag_schema_version_constant() {
    assert_eq!(MACHINE_DIAGNOSTIC_SCHEMA_VERSION, 1);
}
