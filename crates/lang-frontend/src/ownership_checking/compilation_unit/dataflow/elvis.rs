//! Bounded Elvis selection shared by ownership, liveness, and drop planning.
use super::{Checker, ExpressionUse, OwnershipCheckingError};
use crate::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::{Expression, LiteralKind},
    type_checking::{BuiltinType, Copyability, UnitTypeKind},
};

#[derive(Clone, Copy)]
pub(super) enum ElvisSelection {
    OnlyNull,
    Copy,
    Move {
        expression: ExpressionId,
        symbol: UnitSymbolId,
    },
}

impl ElvisSelection {
    pub(super) fn rhs_use(self) -> ExpressionUse {
        match self {
            Self::Move { .. } => ExpressionUse::Consume {
                parameter_span: None,
            },
            _ => ExpressionUse::Read,
        }
    }

    pub(super) fn may_skip_rhs(self) -> bool {
        !matches!(self, Self::OnlyNull)
    }
}

impl Checker<'_> {
    /// For now only nullable name roots and Copyable null literals have no
    /// projected or temporary backing owner to route between the two edges.
    pub(super) fn elvis_selection(
        &self,
        expression: ExpressionId,
        mut left: ExpressionId,
    ) -> Result<Option<ElvisSelection>, OwnershipCheckingError> {
        let Some(result) = self.typed.expression_type(self.unit_expression(expression)) else {
            return Ok(None);
        };
        let result_copy = self.typed.copyability(result);
        loop {
            match self.parsed.ast().expressions().get(left)?.payload() {
                Expression::Group { expression } => left = *expression,
                Expression::Literal(LiteralKind::Null) if result_copy == Copyability::Copyable => {
                    return Ok(Some(ElvisSelection::OnlyNull));
                }
                Expression::Name => {
                    let Some(UnitTypeKind::Nullable(inner)) = self
                        .typed
                        .expression_type(self.unit_expression(left))
                        .and_then(|ty| self.typed.types().get(ty))
                    else {
                        return Ok(None);
                    };
                    let source_copy = self.typed.copyability(*inner);
                    if source_copy == Copyability::Copyable && result_copy == Copyability::Copyable
                    {
                        return Ok(Some(
                            if self.typed.types().get(*inner)
                                == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing))
                            {
                                ElvisSelection::OnlyNull
                            } else {
                                ElvisSelection::Copy
                            },
                        ));
                    }
                    if source_copy == Copyability::MoveOnly
                        && result_copy == Copyability::MoveOnly
                        && !self.type_has_closure_storage(*inner)
                        && let Some(place) = self.place(left)?
                        && place.is_root()
                        && self.symbol_kind(place.root())
                            != Some(crate::name_resolution::SymbolKind::Field)
                    {
                        return Ok(Some(ElvisSelection::Move {
                            expression: left,
                            symbol: place.root(),
                        }));
                    }
                    return Ok(None);
                }
                _ => return Ok(None),
            }
        }
    }
}
