use lang_frontend::{
    ast::ExpressionId, ownership_checking::UnitDropPoint, source::Span, type_checking::BuiltinType,
};

use super::{Builder, IndexReceiver, Lowered, ROp};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{ComparisonOperator, EntityType, ScalarConstant},
    refine::body::RTerm,
};

impl Builder<'_, '_> {
    pub(super) fn container_get_or_null(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .container_get_or_null(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let receiver = descriptor.receiver();
        let Some((loan, created, field_receivers)) = self.shared_container_receiver(
            expression,
            receiver.expression(),
            self.c(descriptor.container_type()),
            span,
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let temporary = self.temporaries.get(&receiver).copied();
        let Some(index) = self.lower_index_with_receiver(
            descriptor.index().expression(),
            &created,
            IndexReceiver::GetOrNull { temporary },
        )?
        else {
            return Ok(Lowered::Diverged);
        };

        let types = self.inputs.typed.types();
        let int = types
            .builtin(BuiltinType::Int)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let boolean = types
            .builtin(BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let int = self.ssa_type(int, span)?;
        let boolean = self.ssa_type(boolean, span)?;
        let zero = self.value(
            ROp::Constant(ScalarConstant::Integer(0)),
            EntityType::Value(int),
            span,
        )?;
        let negative = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: index,
                right: zero,
            },
            EntityType::Value(boolean),
            span,
        )?;
        let absent = self.body.block();
        let upper_cutoff = self.body.block();
        let present = self.body.block();
        let join = self.body.block();
        self.terminate(
            RTerm::Branch {
                condition: negative,
                when_true: absent,
                when_false: upper_cutoff,
            },
            span,
        )?;
        self.block = Some(upper_cutoff);
        let size = self.value(
            ROp::ContainerLength { owner: loan },
            EntityType::Value(int),
            span,
        )?;
        let in_bounds = self.value(
            ROp::Compare {
                operator: ComparisonOperator::LessThan,
                left: index,
                right: size,
            },
            EntityType::Value(boolean),
            span,
        )?;
        self.terminate(
            RTerm::Branch {
                condition: in_bounds,
                when_true: present,
                when_false: absent,
            },
            span,
        )?;

        let element = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let nullable = self.ssa_type(self.c(descriptor.result_type()), span)?;
        let output = self.body.slot(EntityType::Value(nullable));
        self.block = Some(absent);
        self.push(ROp::NullableNull { nullable }, vec![output], span)?;
        self.goto(join, span)?;
        self.block = Some(present);
        let place = self.value(
            ROp::ContainerElementPlace { owner: loan, index },
            EntityType::Place(element),
            span,
        )?;
        if element == nullable {
            self.push(ROp::ReadPlace { place }, vec![output], span)?;
        } else {
            let value = self.value(ROp::ReadPlace { place }, EntityType::Value(element), span)?;
            self.push(
                ROp::NullableWrap {
                    nullable,
                    owner: value,
                },
                vec![output],
                span,
            )?;
        }
        self.goto(join, span)?;
        self.block = Some(join);
        self.end_index_receiver_loans(&created, span)?;
        self.drops(UnitDropPoint::CallReturn(id))?;
        for parent in field_receivers {
            self.drops(UnitDropPoint::AfterExpression(self.unit(parent)))?;
        }
        self.drops(UnitDropPoint::AfterExpression(receiver))?;
        if let Some(owner) = temporary
            && !self.temporaries.contains_key(&receiver)
        {
            // A completed receiver drop also retires its transparent group aliases.
            self.temporaries.retain(|_, slot| *slot != owner);
        }
        Ok(Lowered::Value(output))
    }
}
