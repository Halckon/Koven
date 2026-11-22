//! Bounded Elvis selection shared by ownership, liveness, and drop planning.
use super::{Checker, OwnershipCheckingError};
use crate::{
    ast::ExpressionId,
    parser::{Expression, LiteralKind},
    type_checking::{BuiltinType, Copyability, UnitTypeKind},
};

impl Checker<'_> {
    /// A named or null-literal Copyable source has no temporary owner to move
    /// between edges. Return whether a non-null bypass can exist.
    pub(super) fn copyable_elvis_source(
        &self,
        expression: ExpressionId,
        mut left: ExpressionId,
    ) -> Result<Option<bool>, OwnershipCheckingError> {
        if self
            .typed
            .expression_type(self.unit_expression(expression))
            .is_none_or(|ty| self.typed.copyability(ty) != Copyability::Copyable)
        {
            return Ok(None);
        }
        loop {
            match self.parsed.ast().expressions().get(left)?.payload() {
                Expression::Group { expression } => left = *expression,
                Expression::Literal(LiteralKind::Null) => return Ok(Some(false)),
                Expression::Name => {
                    let Some(UnitTypeKind::Nullable(inner)) = self
                        .typed
                        .expression_type(self.unit_expression(left))
                        .and_then(|ty| self.typed.types().get(ty))
                    else {
                        return Ok(None);
                    };
                    if self.typed.copyability(*inner) != Copyability::Copyable {
                        return Ok(None);
                    }
                    return Ok(Some(
                        self.typed.types().get(*inner)
                            != Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)),
                    ));
                }
                _ => return Ok(None),
            }
        }
    }
}
