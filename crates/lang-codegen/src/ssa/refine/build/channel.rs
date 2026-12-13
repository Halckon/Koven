//! SPEC-0919：受信 channel 原语（`concurrentChannelOpen`、`send`、`clone`、`receive`）的 refine 构建。
//! 调用描述符的 `channel_primitive()` 选择操作；端点接收者只被借用，`send` 的实参按值移入。
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitDropPoint,
    parser::Expression,
    source::Span,
    type_checking::{IntrinsicCallable, IntrinsicTypeConstructor, UnitTypeKind},
};

use super::{Builder, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::EntityType,
    refine::body::ROp,
};

impl Builder<'_, '_> {
    /// channel 原语调用时构建并返回结果；其他表达式返回 `None`。
    pub(super) fn channel_operation(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let id = self.unit(expression);
        let Some(primitive) = self
            .inputs
            .typed
            .call(id)
            .and_then(|call| call.channel_primitive())
        else {
            return Ok(None);
        };
        let ty = self.ssa_type(self.expression_type(expression)?, span)?;
        if primitive == IntrinsicCallable::ChannelOpen {
            let channel = self.value(
                ROp::ChannelOpen { channel: ty },
                EntityType::Value(ty),
                span,
            )?;
            self.drops(UnitDropPoint::CallReturn(id))?;
            return Ok(Some(Lowered::Value(channel)));
        }
        let (
            Expression::Call {
                callee, arguments, ..
            },
            _,
        ) = self.node(expression)?
        else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let (Expression::Member { receiver, .. }, _) = self.node(callee)? else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let element = match primitive {
            IntrinsicCallable::ChannelSend => {
                let argument = arguments
                    .first()
                    .map(|argument| argument.value)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                let receiver_ty = self.expression_type(receiver)?;
                let Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::Sender,
                    arguments: endpoint_args,
                }) = self.inputs.typed.types().get(receiver_ty)
                else {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                };
                let [expected_element] = endpoint_args.as_slice() else {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                };
                let expected_element = *expected_element;
                let Some(value) = self.required(argument)? else {
                    return Ok(Some(Lowered::Diverged));
                };
                let value = self.adapt(value, argument, expected_element)?;
                self.deliver(argument);
                Some(value)
            }
            _ => None,
        };
        let (endpoint, created, view_read) = self.rc_owner(receiver)?;
        let operation = match (primitive, element) {
            (IntrinsicCallable::ChannelSend, Some(value)) => ROp::ChannelSend {
                sender: endpoint,
                value,
            },
            (IntrinsicCallable::SenderClone, None) => ROp::SenderClone { sender: endpoint },
            (IntrinsicCallable::ChannelReceive, None) => ROp::ChannelReceive { receiver: endpoint },
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        };
        let result = self.value(operation, EntityType::Value(ty), span)?;
        for loan in created.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for read in view_read {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        Ok(Some(Lowered::Value(result)))
    }
}
