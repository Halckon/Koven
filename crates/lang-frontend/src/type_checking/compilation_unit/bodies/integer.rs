use crate::type_checking::{IntegerOperationKind, UnitExpressionId, UnitTypeId};

/// Phase 2 已确认整数 receiver 的具名操作；下游不再解释成员拼写。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitIntegerOperationDescriptor {
    expression: UnitExpressionId,
    receiver: UnitExpressionId,
    argument: Option<UnitExpressionId>,
    receiver_type: UnitTypeId,
    result_type: UnitTypeId,
    kind: IntegerOperationKind,
    safe: bool,
}
impl UnitIntegerOperationDescriptor {
    pub(crate) const fn new(
        expression: UnitExpressionId,
        receiver: UnitExpressionId,
        argument: Option<UnitExpressionId>,
        receiver_type: UnitTypeId,
        result_type: UnitTypeId,
        kind: IntegerOperationKind,
    ) -> Self {
        Self {
            expression,
            receiver,
            argument,
            receiver_type,
            result_type,
            kind,
            safe: false,
        }
    }
    pub(crate) const fn with_safe(mut self, safe: bool) -> Self {
        self.safe = safe;
        self
    }
    /// 返回调用表达式的稳定身份。
    #[must_use]
    pub const fn expression(self) -> UnitExpressionId {
        self.expression
    }
    /// 返回仅求值一次的整数接收者。
    #[must_use]
    pub const fn receiver(self) -> UnitExpressionId {
        self.receiver
    }
    /// 返回在接收者之后求值的实参。
    #[must_use]
    pub const fn argument(self) -> Option<UnitExpressionId> {
        self.argument
    }
    /// 返回已绑定的整数类型。
    #[must_use]
    pub const fn receiver_type(self) -> UnitTypeId {
        self.receiver_type
    }
    /// 返回操作的目标结果类型。
    #[must_use]
    pub const fn result_type(self) -> UnitTypeId {
        self.result_type
    }
    /// 返回稳定 intrinsic 身份。
    #[must_use]
    pub const fn kind(self) -> IntegerOperationKind {
        self.kind
    }
    /// SPEC-1196：是否为安全调用 `r?.op()`。
    #[must_use]
    pub const fn safe(self) -> bool {
        self.safe
    }
}

impl super::CompilationUnitTypes {
    pub(super) fn integer_operations_are_valid(&self) -> bool {
        use crate::type_checking::{
            ExpressionCategory, UnitTypeKind,
            integer::{admits_code_point_form, admits_numeric_operation, is_integer_builtin},
        };
        let mut previous = None;
        self.integer_operations.iter().all(|fact| {
            let integer = |ty| {
                matches!(self.types().get(ty), Some(UnitTypeKind::Builtin(builtin))
                    if is_integer_builtin(*builtin))
            };
            // 转换事实按 Guide 04 的 receiver/目标组合复核，浮点 receiver 只允许显式转换。
            let admitted = |receiver, kind, target| match (
                self.types().get(receiver),
                self.types().get(target),
            ) {
                (Some(UnitTypeKind::Builtin(receiver)), Some(UnitTypeKind::Builtin(target))) => {
                    admits_numeric_operation(*receiver, kind, Some(*target))
                        || admits_code_point_form(*receiver, kind, *target)
                }
                _ => false,
            };
            let ordered = previous.is_none_or(|expression| expression < fact.expression);
            previous = Some(fact.expression);
            ordered
                && fact.expression.source_unit() == fact.receiver.source_unit()
                && fact.expression != fact.receiver
                && self.expression_type(fact.expression) == Some(fact.result_type)
                && self.expression_type(fact.receiver) == Some(fact.receiver_type)
                && self.expression_category(fact.expression) == Some(ExpressionCategory::Temporary)
                && {
                    let effective_receiver = if fact.safe {
                        match self.types().get(fact.receiver_type) {
                            Some(UnitTypeKind::Nullable(inner)) => *inner,
                            _ => fact.receiver_type,
                        }
                    } else {
                        fact.receiver_type
                    };
                    match fact.kind {
                        IntegerOperationKind::Invert if fact.safe => {
                            integer(effective_receiver)
                                && fact.argument.is_none()
                                && self.types().get(fact.result_type)
                                    == Some(&UnitTypeKind::Nullable(effective_receiver))
                        }
                        IntegerOperationKind::Invert => {
                            integer(fact.receiver_type)
                                && fact.argument.is_none()
                                && fact.receiver_type == fact.result_type
                        }
                        IntegerOperationKind::CheckedConvert if fact.safe => {
                            fact.argument.is_none()
                                && matches!(self.types().get(fact.result_type),
                                Some(UnitTypeKind::Nullable(inner))
                                    if admitted(effective_receiver, fact.kind, *inner))
                        }
                        IntegerOperationKind::CheckedConvert => {
                            fact.argument.is_none()
                                && admitted(fact.receiver_type, fact.kind, fact.result_type)
                        }
                        IntegerOperationKind::ConvertOrNull => {
                            fact.argument.is_none()
                                && matches!(self.types().get(fact.result_type),
                                Some(UnitTypeKind::Nullable(inner))
                                    if admitted(effective_receiver, fact.kind, *inner))
                        }
                        IntegerOperationKind::CheckedArithmetic(_) => {
                            integer(fact.receiver_type)
                                && self.types().get(fact.result_type)
                                    == Some(&UnitTypeKind::Nullable(fact.receiver_type))
                                && fact.argument.is_some_and(|argument| {
                                    argument != fact.expression
                                        && argument.source_unit() == fact.expression.source_unit()
                                        && self.expression_type(argument).is_some_and(|ty| {
                                            ty == fact.receiver_type
                                                || self.types().get(ty)
                                                    == Some(&UnitTypeKind::Builtin(
                                                        crate::type_checking::BuiltinType::Nothing,
                                                    ))
                                        })
                                })
                                && !fact.safe
                        }
                    }
                }
        })
    }
}
