use crate::machine_diagnostic_schema::{
    MACHINE_DIAGNOSTIC_SCHEMA_VERSION, MachineDetailKind, machine_detail_kind_label,
    machine_severity_label,
};

#[test]
fn machine_diagnostic_schema_labels_and_version() {
    assert_eq!(MACHINE_DIAGNOSTIC_SCHEMA_VERSION, 1);
    assert_eq!(machine_severity_label(true), "error");
    assert_eq!(machine_severity_label(false), "warning");
    assert_eq!(machine_detail_kind_label(MachineDetailKind::Label), "label");
    assert_eq!(machine_detail_kind_label(MachineDetailKind::Note), "note");
    assert_eq!(machine_detail_kind_label(MachineDetailKind::Help), "help");
}
