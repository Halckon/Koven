//! 新声明仅完成语法交接时的统一语义门；不得按普通 owned 函数误编。
use crate::{
    parser::{FunctionForm, FunctionResultSource, Item},
    source::Span,
};

use super::result_source_kernel::{DeclarationFrontierRejection, classify_declaration_frontier};

pub(super) fn unsupported_declaration(
    item: &Item,
    authorized_producer: bool,
) -> Option<(Span, &'static str)> {
    let Item::Function {
        extension_receiver,
        form,
        ..
    } = item
    else {
        return None;
    };
    let carrier_from_span = match form {
        FunctionForm::Explicit {
            result_source: Some(FunctionResultSource::Carrier(source)),
            ..
        } => Some(source.from_span),
        _ => None,
    };
    match classify_declaration_frontier(
        true,
        extension_receiver.is_some(),
        carrier_from_span.is_some(),
        authorized_producer,
    ) {
        DeclarationFrontierRejection::Allowed => None,
        DeclarationFrontierRejection::ExtensionReceiver => extension_receiver.as_ref().map(|r| {
            (
                r.dot_span,
                "extension receiver ownership and lowering are not yet implemented",
            )
        }),
        DeclarationFrontierRejection::UnauthorizedCarrierProducer => {
            carrier_from_span.map(|span| (span, "carrier producer source is not authorized"))
        }
    }
}
