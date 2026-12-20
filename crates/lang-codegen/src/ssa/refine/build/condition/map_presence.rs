//! Presence reads the original, currently live provider value slot without projection.
use super::*;
use lang_frontend::{
    ownership_checking::MapIterationComponent,
    parser::{BinaryOperator, LiteralKind},
    type_checking::{UnitNullComparisonDescriptor, UnitStatementId},
};

impl Builder<'_, '_> {
    pub(super) fn map_value_presence_branch(
        &mut self,
        input: ConditionInput,
        payload: &Expression,
        span: Span,
        (fact, statement): (UnitNullComparisonDescriptor, UnitStatementId),
    ) -> Result<(), LoweringError> {
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let id = self.unit(input.expression);
        let descriptor = self
            .inputs
            .typed
            .map_iteration(statement)
            .ok_or_else(missing)?;
        let plan = self
            .inputs
            .owned
            .map_iteration(statement)
            .ok_or_else(missing)?;
        let value = plan.loan(MapIterationComponent::Value);
        // The active frame is installed immediately after MapIterationValueLoan { source,
        // cursor }; the binding must still refer to that frame's exact child loan.
        let active = self
            .loops
            .last()
            .filter(|frame| frame.statement == statement)
            .ok_or_else(missing)?;
        let frame = active.map_for.ok_or_else(missing)?;
        let nullable = self.ssa_type(self.c(fact.nullable_type()), span)?;
        let map = self.ssa_type(self.c(descriptor.source_type()), span)?;
        if plan.descriptor() != descriptor
            || descriptor.value_binding() != fact.symbol()
            || descriptor.value_type() != fact.nullable_type()
            || value.statement() != statement
            || value.source() != descriptor.source()
            || value.binding() != fact.symbol()
            || Some(value.origin()) != plan.source()
            || frame.value_binding != fact.symbol()
            || self.borrowed.get(&fact.symbol()) != Some(&frame.value_loan)
            || self.body.slots.get(frame.value_loan.0)
                != Some(&EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: nullable,
                })
            || self.body.slots.get(frame.source_loan.0)
                != Some(&EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: map,
                })
            || self.body.slots.get(frame.cursor.0) != Some(&EntityType::Value(frame.cursor_ty))
        {
            return Err(missing());
        }
        let (on_non_null, on_null) = if fact.non_null_when_true() {
            (input.when_true, input.when_false)
        } else {
            (input.when_false, input.when_true)
        };
        let Expression::Binary {
            left,
            operator,
            right,
            ..
        } = payload
        else {
            return Err(missing());
        };
        let name = match (self.node(*left)?, self.node(*right)?) {
            ((Expression::Name, name), (Expression::Literal(LiteralKind::Null), _))
            | ((Expression::Literal(LiteralKind::Null), _), (Expression::Name, name)) => name,
            _ => return Err(missing()),
        };
        if fact.expression() != id
            || self.reference(name)? != fact.symbol()
            || !matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual)
            || fact.non_null_when_true() != (*operator == BinaryOperator::NotEqual)
        {
            return Err(missing());
        }
        let flag = self.typed_value(
            ROp::NullableLoanIsNull {
                source: frame.value_loan,
            },
            input.expression,
        )?;
        self.drops(UnitDropPoint::AfterExpression(self.unit(*left)))?;
        self.drops(UnitDropPoint::AfterExpression(self.unit(*right)))?;
        self.drops(UnitDropPoint::AfterBinaryOperands(id))?;
        self.terminate(
            RTerm::Branch {
                condition: flag,
                when_true: on_null,
                when_false: on_non_null,
            },
            input.control_span.unwrap_or(span),
        )
    }
}
