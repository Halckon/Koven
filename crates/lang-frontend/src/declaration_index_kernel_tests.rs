use crate::{
    declaration_index_kernel::{
        SignatureEndSource, resolve_signature_end_by, should_export_ordinary_function,
        signature_end_source,
    },
    parser::FunctionForm,
};

#[test]
fn resolve_signature_end_short_circuits_non_block_bodies() {
    assert_eq!(
        resolve_signature_end_by::<u8, u8>(SignatureEndSource::Absent, 42, |_| {
            panic!("block_start must not run for Absent body");
        }),
        Ok(42)
    );
    assert_eq!(
        resolve_signature_end_by::<u8, u8>(SignatureEndSource::EqualsStart(17), 42, |_| {
            panic!("block_start must not run for Expression body");
        }),
        Ok(17)
    );
    assert_eq!(
        resolve_signature_end_by::<u8, u8>(SignatureEndSource::Block(3), 42, |b| Ok(usize::from(
            b
        ) + 10)),
        Ok(13)
    );
    assert_eq!(
        resolve_signature_end_by::<u8, u8>(SignatureEndSource::Block(3), 42, |_| Err(9)),
        Err(9)
    );
}

#[test]
fn export_ordinary_function_and_implicit_absent_projection() {
    assert_eq!(
        signature_end_source(&FunctionForm::ImplicitUnitAbsent),
        SignatureEndSource::Absent
    );
    assert!(should_export_ordinary_function(true, false));
    assert!(!should_export_ordinary_function(true, true));
    assert!(!should_export_ordinary_function(false, false));
    assert!(!should_export_ordinary_function(false, true));
}
