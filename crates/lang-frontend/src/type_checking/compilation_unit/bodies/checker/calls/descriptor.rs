//! Typed call facts published after successful candidate checking.

use super::*;

impl BodyChecker<'_> {
    pub(super) fn record_call(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        callee: ExpressionId,
        arguments: &[CallArgument],
        candidate: &CallCandidate,
        mapping: &[usize],
    ) {
        let receiver = candidate.receiver.and_then(|(mode, ty)| {
            let payload = self
                .file(source)
                .ast()
                .expressions()
                .get(callee)
                .expect("validated callee expression identity")
                .payload();
            let (origin, category) = match payload {
                Expression::Member { receiver, .. } => (
                    UnitCallReceiverOrigin::Expression(UnitExpressionId::new(source, *receiver)),
                    self.expression_category(source, *receiver),
                ),
                _ => (
                    UnitCallReceiverOrigin::ImplicitThis(self.current_owner?),
                    crate::type_checking::ExpressionCategory::Place,
                ),
            };
            Some(UnitCallReceiverDescriptor {
                origin,
                mode,
                category,
                ty,
                qualified_super: matches!(payload, Expression::SuperMember { .. }),
            })
        });
        let descriptors = mapping
            .iter()
            .enumerate()
            .map(|(argument_index, &parameter_index)| {
                let parameter = &candidate.parameters[parameter_index];
                UnitCallArgumentDescriptor {
                    argument_index,
                    parameter_index,
                    category: self.expression_category(source, arguments[argument_index].value),
                    mode: parameter.mode,
                    parameter_type: parameter.ty,
                    cross_thread: candidate.cross_thread_parameters.contains(&parameter_index),
                }
            })
            .collect();
        let function_type = self.signatures.types_mut().intern(UnitTypeKind::Function {
            move_only: candidate.move_only,
            parameters: candidate
                .parameters
                .iter()
                .map(|parameter| UnitFunctionParameterType::new(parameter.mode, parameter.ty))
                .collect(),
            return_type: candidate.return_type,
        });
        let callee = UnitExpressionId::new(source, callee);
        self.parts.expression_types.insert(callee, function_type);
        self.parts
            .expression_categories
            .insert(callee, crate::type_checking::ExpressionCategory::Temporary);
        // SPEC-0919：channel 成员的受信原语身份，后端据此选择 channel 操作。
        let channel_primitive = match candidate.target {
            UnitCallTarget::External(external) => match self.environment.binding(external) {
                Some(crate::type_checking::ExternalTypeBinding::IntrinsicCallable(
                    callable @ (crate::type_checking::IntrinsicCallable::ChannelSend
                    | crate::type_checking::IntrinsicCallable::SenderClone
                    | crate::type_checking::IntrinsicCallable::ChannelReceive),
                )) => Some(*callable),
                _ => None,
            },
            _ => None,
        };
        self.parts.calls.push(UnitCallDescriptor {
            text_primitive: None,
            channel_primitive,
            display_requirement: self.display_requirement().is_some_and(|requirement| {
                matches!(requirement.target(), UnitCallableTarget::Symbol(symbol)
                    if candidate.target == UnitCallTarget::Symbol(symbol))
            }),
            expression: UnitExpressionId::new(source, expression),
            instance: UnitCallableInstanceKey {
                target: candidate.target,
                type_arguments: candidate.instance_arguments.clone(),
            },
            return_type: candidate.return_type,
            receiver,
            result_source: candidate.result_source,
            range_construction: None,
            arguments: descriptors,
            aborts: candidate.aborts,
            prints_line: candidate.prints_line,
        });
    }
}
