//! Shared syntax-only logical index identity; caller-specific place/source gates stay upstream.
use super::{
    ElementIndexIdentity, OwnershipCheckingError,
    element_index_kernel::{
        fold_integer_magnitude, fold_prefix_identity, index_identity_from_value,
    },
};
use crate::{
    ast::ExpressionId,
    parser::{Expression, LiteralKind, PrefixOperator},
};

pub(super) fn element_index_identity(
    sources: &crate::source::SourceMap,
    parsed: &crate::parser::ParsedFile,
    expression: ExpressionId,
) -> Result<ElementIndexIdentity, OwnershipCheckingError> {
    let node = parsed.ast().expressions().get(expression)?;
    match node.payload() {
        Expression::Literal(LiteralKind::Integer(kind)) => {
            let value = fold_integer_magnitude(crate::type_checking::integer_literal_magnitude(
                sources.slice(node.span())?,
                *kind,
            ));
            Ok(index_identity_from_value(value))
        }
        Expression::Group { expression } => element_index_identity(sources, parsed, *expression),
        Expression::Prefix {
            operator: PrefixOperator::Minus,
            operand,
            ..
        } => Ok(fold_prefix_identity(
            true,
            element_index_identity(sources, parsed, *operand)?,
        )),
        Expression::Prefix {
            operator: PrefixOperator::Plus,
            operand,
            ..
        } => Ok(fold_prefix_identity(
            false,
            element_index_identity(sources, parsed, *operand)?,
        )),
        _ => Ok(ElementIndexIdentity::Unknown),
    }
}

#[cfg(test)]
mod tests;
