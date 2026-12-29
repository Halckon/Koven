use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    source::Span,
    type_checking::{
        BuiltinType, IntrinsicTypeConstructor, UnitContainerLookupPosition, UnitTypeKind,
    },
};

use super::{Builder, IndexReceiver, Lowered, ProjectionLoan, ROp};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{BinaryOperator, ComparisonOperator, EntityType, ScalarConstant},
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
        let container_type = self.c(descriptor.container_type());
        let view = matches!(
            self.inputs.typed.types().get(container_type),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::View,
                ..
            })
        );
        let receiver_loan = if view {
            self.view_receiver(receiver.expression(), span)?
        } else {
            self.shared_container_receiver(expression, receiver.expression(), container_type, span)?
        };
        let Some((loan, created, field_receivers)) = receiver_loan else {
            return Ok(Lowered::Diverged);
        };
        self.note_index_receiver(receiver.expression(), &created)?;
        let temporary = self.temporaries.get(&receiver).copied();
        let types = self.inputs.typed.types();
        let int = types
            .builtin(BuiltinType::Int)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let boolean = types
            .builtin(BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let int = self.ssa_type(int, span)?;
        let boolean = self.ssa_type(boolean, span)?;
        let length = if view {
            ROp::RangeLength { view: loan }
        } else {
            ROp::ContainerLength { owner: loan }
        };
        let index = match descriptor.position() {
            UnitContainerLookupPosition::Index(index) => {
                let Some(index) = self.lower_index_with_receiver(
                    index.expression(),
                    &created,
                    IndexReceiver::GetOrNull { temporary },
                )?
                else {
                    return Ok(Lowered::Diverged);
                };
                index
            }
            UnitContainerLookupPosition::First => self.value(
                ROp::Constant(ScalarConstant::Integer(0)),
                EntityType::Value(int),
                span,
            )?,
            // `size - 1`：空容器得到 -1，由下面的负下标检查给出 null；size 非负，减一不会溢出。
            UnitContainerLookupPosition::Last => {
                let size = self.value(length.clone(), EntityType::Value(int), span)?;
                let one = self.value(
                    ROp::Constant(ScalarConstant::Integer(1)),
                    EntityType::Value(int),
                    span,
                )?;
                self.value(
                    ROp::Binary {
                        operator: BinaryOperator::Subtract,
                        left: size,
                        right: one,
                    },
                    EntityType::Value(int),
                    span,
                )?
            }
        };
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
        let size = self.value(length, EntityType::Value(int), span)?;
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
            if view {
                ROp::RangeElementPlace { view: loan, index }
            } else {
                ROp::ContainerElementPlace { owner: loan, index }
            },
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

    /// 具名 View（`borrow val` 或形参）的共享借用。
    fn view_receiver(
        &mut self,
        receiver: ExpressionId,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        Ok(self
            .borrow_call_operand_loan(receiver, None, span)?
            .map(|(loan, created, _)| (loan, created, Vec::new())))
    }
}
