use crate::{
    ast::{ExpressionId, StatementId, TypeRefId},
    declaration_index_kernel::{
        SignatureEndSource, resolve_signature_end_by, should_export_ordinary_function,
        signature_end_source,
    },
    parser::{FunctionBody, FunctionForm},
    source::Span,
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
fn export_ordinary_function_and_all_function_form_projections() {
    let block_id = StatementId::from_raw_for_verification(7);
    let expr_id = ExpressionId::from_raw_for_verification(11);
    let type_ref = TypeRefId::from_raw_for_verification(3);
    let colon_span = Span::synthetic_for_verification();
    let equals_span = Span::synthetic_range_for_verification(19, 20);

    assert_eq!(
        signature_end_source(&FunctionForm::ImplicitUnitAbsent),
        SignatureEndSource::Absent
    );
    assert_eq!(
        signature_end_source(&FunctionForm::ImplicitUnitBlock(block_id)),
        SignatureEndSource::Block(block_id)
    );
    assert_eq!(
        signature_end_source(&FunctionForm::Explicit {
            colon_span,
            type_ref,
            result_source: None,
            body: FunctionBody::Absent,
        }),
        SignatureEndSource::Absent
    );
    assert_eq!(
        signature_end_source(&FunctionForm::Explicit {
            colon_span,
            type_ref,
            result_source: None,
            body: FunctionBody::Block(block_id),
        }),
        SignatureEndSource::Block(block_id)
    );
    assert_eq!(
        signature_end_source(&FunctionForm::Explicit {
            colon_span,
            type_ref,
            result_source: None,
            body: FunctionBody::Expression {
                equals_span,
                expression: expr_id,
            },
        }),
        SignatureEndSource::EqualsStart(19)
    );
    assert!(should_export_ordinary_function(true, false));
    assert!(!should_export_ordinary_function(true, true));
    assert!(!should_export_ordinary_function(false, false));
    assert!(!should_export_ordinary_function(false, true));
}
