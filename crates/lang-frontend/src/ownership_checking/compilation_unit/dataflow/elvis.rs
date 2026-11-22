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
    OnlyNullClosure,
    Copy,
    CopyFromTemporary {
        owner: ExpressionId,
    },
    BorrowedProjection,
    Move {
        expression: ExpressionId,
        symbol: UnitSymbolId,
    },
}

impl ElvisSelection {
    pub(super) fn rhs_use(self) -> ExpressionUse {
        match self {
            Self::Move { .. } | Self::BorrowedProjection | Self::OnlyNullClosure => {
                ExpressionUse::Consume {
                    parameter_span: None,
                }
            }
            _ => ExpressionUse::Read,
        }
    }

    pub(super) fn may_skip_rhs(self) -> bool {
        !matches!(self, Self::OnlyNull | Self::OnlyNullClosure)
    }
}

impl Checker<'_> {
    pub(super) fn known_null_closure_rhs(
        &self,
        expression: ExpressionId,
        payload: &Expression,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        let Expression::Binary {
            left,
            operator: crate::parser::BinaryOperator::Elvis,
            right,
            ..
        } = payload
        else {
            return Ok(None);
        };
        Ok(matches!(
            self.elvis_selection(expression, *left)?,
            Some(ElvisSelection::OnlyNullClosure)
        )
        .then_some(*right))
    }

    fn elvis_fallback_is_lambda(
        &self,
        result: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        let Expression::Binary { right, .. } =
            self.parsed.ast().expressions().get(result)?.payload()
        else {
            return Ok(false);
        };
        let mut right = *right;
        while let Expression::Group { expression } =
            self.parsed.ast().expressions().get(right)?.payload()
        {
            right = *expression;
        }
        Ok(matches!(
            self.parsed.ast().expressions().get(right)?.payload(),
            Expression::Lambda { .. }
        ))
    }

    /// Classify only operands whose selection and owner cleanup are known.
    pub(super) fn elvis_selection(
        &self,
        expression: ExpressionId,
        mut left: ExpressionId,
    ) -> Result<Option<ElvisSelection>, OwnershipCheckingError> {
        let Some(result) = self.typed.expression_type(self.unit_expression(expression)) else {
            return Ok(None);
        };
        let result_copy = self.typed.copyability(result);
        let null_rhs = if result_copy == Copyability::Copyable {
            Some(ElvisSelection::OnlyNull)
        } else if matches!(
            self.typed.types().get(result),
            Some(UnitTypeKind::Function { .. })
        ) && self.elvis_fallback_is_lambda(expression)?
        {
            Some(ElvisSelection::OnlyNullClosure)
        } else {
            None
        };
        loop {
            match self.parsed.ast().expressions().get(left)?.payload() {
                Expression::Group { expression } => left = *expression,
                Expression::Literal(LiteralKind::Null) => return Ok(null_rhs),
                Expression::Name => {
                    let Some(UnitTypeKind::Nullable(inner)) = self
                        .typed
                        .expression_type(self.unit_expression(left))
                        .and_then(|ty| self.typed.types().get(ty))
                    else {
                        return Ok(None);
                    };
                    if self.typed.types().get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)) {
                        return Ok(null_rhs);
                    }
                    let source_copy = self.typed.copyability(*inner);
                    if source_copy == Copyability::Copyable && result_copy == Copyability::Copyable {
                        return Ok(Some(ElvisSelection::Copy));
                    }
                    if source_copy == Copyability::MoveOnly
                        && result_copy == Copyability::MoveOnly
                        && !self.type_has_closure_storage(*inner)
                        && let Some(place) = self.place(left)?
                    {
                        return Ok(Some(
                            if place.is_root() && self.symbol_kind(place.root()) != Some(crate::name_resolution::SymbolKind::Field) {
                                ElvisSelection::Move {
                                    expression: left,
                                    symbol: place.root(),
                                }
                            } else {
                                ElvisSelection::BorrowedProjection
                            },
                        ));
                    }
                    return Ok(None);
                }
                Expression::Index { .. } if result_copy == Copyability::Copyable => {
                    let copyable_nullable_element = self
                        .typed
                        .expression_type(self.unit_expression(left))
                        .and_then(|ty| self.typed.types().get(ty))
                        .is_some_and(|ty| matches!(ty, UnitTypeKind::Nullable(inner)
                            if self.typed.copyability(*inner) == Copyability::Copyable));
                    if copyable_nullable_element && let Some(owner) = self.temporary_element_owner(left)? {
                        return Ok(Some(ElvisSelection::CopyFromTemporary {
                            owner: owner.expression(),
                        }));
                    }
                    return Ok(None);
                }
                Expression::Member { .. } | Expression::Index { .. }
                    if result_copy == Copyability::MoveOnly
                        && self.typed.expression_type(self.unit_expression(left)).is_some_and(|ty| {
                            matches!(self.typed.types().get(ty), Some(UnitTypeKind::Nullable(inner))
                                if self.typed.copyability(*inner) == Copyability::MoveOnly)
                        })
                        && self.place(left)?.is_some_and(|place| !place.is_root()) =>
                {
                    // A resolved field/element must pass the usual partial-move
                    // checks before it could select an owned result.
                    return Ok(Some(ElvisSelection::BorrowedProjection));
                }
                _ => return Ok(None),
            }
        }
    }
}
