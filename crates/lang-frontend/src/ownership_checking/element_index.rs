//! Shared syntax-only logical index identity; caller-specific place/source gates stay upstream.
use super::{
    ElementIndexIdentity, OwnershipCheckingError,
    element_index_kernel::{
        fold_integer_magnitude, fold_prefix_identity, index_identity_from_value,
    },
};
use crate::{
    ast::ExpressionId,
    parser::{Expression, LiteralKind, PrefixOperator, SyntaxAst},
    source::{SourceError, Span},
};

pub(super) fn element_index_identity(
    sources: &crate::source::SourceMap,
    parsed: &crate::parser::ParsedFile,
    expression: ExpressionId,
) -> Result<ElementIndexIdentity, OwnershipCheckingError> {
    syntax_index(parsed.ast(), expression, |span| sources.slice(span))
}

/// 两个正式入口与影子投影共用语法折叠，调用方从各自的同源快照读取字面量。
pub(super) fn syntax_index<'a>(
    ast: &SyntaxAst,
    expression: ExpressionId,
    slice: impl Fn(Span) -> Result<&'a str, SourceError> + Copy,
) -> Result<ElementIndexIdentity, OwnershipCheckingError> {
    let node = ast.expressions().get(expression)?;
    match node.payload() {
        Expression::Literal(LiteralKind::Integer(kind)) => {
            let value = fold_integer_magnitude(crate::type_checking::integer_literal_magnitude(
                slice(node.span())?,
                *kind,
            ));
            Ok(index_identity_from_value(value))
        }
        Expression::Group { expression } => syntax_index(ast, *expression, slice),
        Expression::Prefix {
            operator: PrefixOperator::Minus,
            operand,
            ..
        } => Ok(fold_prefix_identity(
            true,
            syntax_index(ast, *operand, slice)?,
        )),
        Expression::Prefix {
            operator: PrefixOperator::Plus,
            operand,
            ..
        } => Ok(fold_prefix_identity(
            false,
            syntax_index(ast, *operand, slice)?,
        )),
        _ => Ok(ElementIndexIdentity::Unknown),
    }
}

#[cfg(test)]
mod tests;
