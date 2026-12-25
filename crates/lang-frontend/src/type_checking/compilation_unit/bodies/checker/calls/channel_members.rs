//! SPEC-0917：`Sender<T>`/`Receiver<T>` 的内建成员候选。
//!
//! 成员借用接收者，经普通候选流程完成实参映射、类型检查与调用描述符发布：
//! `send(own value: T): Boolean`、`clone(): Sender<T>`、`receive(): T?`。
use super::*;
use crate::{
    source::Span,
    type_checking::{IntrinsicCallable, IntrinsicTypeConstructor},
};

impl BodyChecker<'_> {
    /// 接收者是 channel 端点时返回其成员候选（未知成员为空集合）；其他接收者返回 `None`。
    pub(super) fn channel_member_candidates(
        &mut self,
        receiver_type: UnitTypeId,
        name_span: Span,
    ) -> Result<Option<Vec<CallCandidate>>, CompilationUnitTypeError> {
        let Some(UnitTypeKind::Intrinsic {
            constructor:
                constructor @ (IntrinsicTypeConstructor::Sender | IntrinsicTypeConstructor::Receiver),
            arguments,
        }) = self.signatures.types().get(receiver_type).cloned()
        else {
            return Ok(None);
        };
        let [element] = arguments.as_slice() else {
            return Ok(None);
        };
        let name = self
            .sources
            .slice(name_span)
            .map_err(TypeCheckingError::from)?;
        let boolean = self.builtin(BuiltinType::Boolean);
        let (callable, parameters, return_type) = match (constructor, name) {
            (IntrinsicTypeConstructor::Sender, "send") => {
                (IntrinsicCallable::ChannelSend, vec![*element], boolean)
            }
            (IntrinsicTypeConstructor::Sender, "clone") => {
                (IntrinsicCallable::SenderClone, Vec::new(), receiver_type)
            }
            (IntrinsicTypeConstructor::Receiver, "receive") => {
                let nullable = match self.signatures.types().get(*element) {
                    Some(UnitTypeKind::Nullable(_)) => *element,
                    _ => self
                        .signatures
                        .types_mut()
                        .intern(UnitTypeKind::Nullable(*element)),
                };
                (IntrinsicCallable::ChannelReceive, Vec::new(), nullable)
            }
            _ => return Ok(Some(Vec::new())),
        };
        let Some(external) = self.environment.intrinsic_callable_symbol(callable) else {
            return Ok(Some(Vec::new()));
        };
        // Guide 07：`send` 的 value 位置带跨线程 effect；`clone` 与 `receive` 没有形参。
        let cross_thread_parameters = match callable {
            IntrinsicCallable::ChannelSend => BTreeSet::from([0]),
            _ => BTreeSet::new(),
        };
        Ok(Some(vec![CallCandidate {
            target: UnitCallTarget::External(external),
            declaration_span: None,
            type_parameters: Vec::new(),
            move_only: false,
            parameters: parameters
                .into_iter()
                .map(|ty| MappedParameter {
                    name: Some("value".to_owned()),
                    mode: ParameterMode::Value,
                    ty,
                    span: None,
                })
                .collect(),
            parameter_symbols: Vec::new(),
            return_type,
            result_source: crate::type_checking::CallableResultSource::Owned,
            instance_arguments: vec![*element],
            receiver: Some((ParameterMode::Borrow, receiver_type)),
            member_owner: None,
            cross_thread_parameters,
            aborts: false,
            prints_line: false,
        }]))
    }
}
