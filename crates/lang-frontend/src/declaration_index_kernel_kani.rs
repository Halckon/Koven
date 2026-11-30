//! Kani 有界模型检验 harness：验证 `declaration_index_kernel` 的签名终点短路解析、函数形态投影与导出门禁。

use crate::{
    ast::{ExpressionId, StatementId, TypeRefId},
    declaration_index_kernel::{
        SignatureEndSource, resolve_signature_end_by, should_export_ordinary_function,
        signature_end_source,
    },
    parser::{FunctionBody, FunctionForm},
    source::Span,
};

#[kani::proof]
fn verify_resolve_signature_end_short_circuit_full_usize() {
    let tag: u8 = kani::any::<u8>() % 3;
    let node_end: usize = kani::any();
    let eq_start: usize = kani::any();
    let block_id: usize = kani::any();
    let block_ok: bool = kani::any();
    let block_pos: usize = kani::any();
    let err_code: u8 = kani::any();

    let source = match tag {
        0 => SignatureEndSource::Absent,
        1 => SignatureEndSource::EqualsStart(eq_start),
        _ => SignatureEndSource::Block(block_id),
    };
    let mut block_called = false;

    let res: Result<usize, u8> = resolve_signature_end_by(source, node_end, |b| {
        block_called = true;
        assert_eq!(b, block_id);
        if block_ok {
            Ok(block_pos)
        } else {
            Err(err_code)
        }
    });

    assert_eq!(block_called, tag == 2);
    match tag {
        0 => assert_eq!(res, Ok(node_end)),
        1 => assert_eq!(res, Ok(eq_start)),
        _ if block_ok => assert_eq!(res, Ok(block_pos)),
        _ => assert_eq!(res, Err(err_code)),
    }
}

#[kani::proof]
fn verify_signature_end_source_all_function_forms() {
    let block_id = StatementId::from_raw_for_verification(kani::any());
    let expr_id = ExpressionId::from_raw_for_verification(kani::any());
    let type_ref = TypeRefId::from_raw_for_verification(kani::any());
    let colon_span = Span::synthetic_for_verification();
    let eq_start: usize = kani::any();
    let eq_end: usize = kani::any();
    kani::assume(eq_start <= eq_end);
    let equals_span = Span::synthetic_range_for_verification(eq_start, eq_end);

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
        SignatureEndSource::EqualsStart(eq_start)
    );
}

#[kani::proof]
fn verify_should_export_ordinary_function_exhaustive() {
    let has_name: bool = kani::any();
    let has_ext: bool = kani::any();
    assert_eq!(
        should_export_ordinary_function(has_name, has_ext),
        has_name && !has_ext
    );
}
