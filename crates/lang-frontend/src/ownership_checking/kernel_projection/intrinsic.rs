//! 内建操作（容器、Map、整数、String、Rc 与 Thread.join）的操作数模式：这些调用没有一般调用事实，按 Guide 的
//! 参数契约给出 receiver 与实参的传递模式。

use super::expr::{Operand, operand};
use super::{Builder, Val};
use crate::{
    ast::ExpressionId,
    type_checking::{ParameterMode, RcOperationKind, UnitExpressionId},
};

impl Builder<'_> {
    /// 内建容器、Map、整数、String 与 Rc 操作没有一般调用事实；按 Guide 第 04、12、13 章的参数契约
    /// 给出 receiver 与实参的模式。未覆盖的内建操作返回 None。
    pub(super) fn intrinsic_operands(
        &self,
        id: UnitExpressionId,
        arguments: &[crate::parser::CallArgument],
    ) -> Result<Option<Vec<Operand>>, String> {
        use ParameterMode::{Borrow, Inout, Value};
        let typed = self.src.typed;
        let (receiver, rest): (Option<Operand>, Vec<Operand>) =
            if let Some(found) = typed.container_construction(id) {
                if found.parameter_modes().len() != arguments.len() {
                    return Err("general: construction arguments differ from its fact".into());
                }
                let rest = arguments
                    .iter()
                    .zip(found.parameter_modes())
                    .map(|(argument, mode)| Operand {
                        value: argument.value,
                        mode: *mode,
                        marker: None,
                        receiver: false,
                        two_phase: false,
                        borrow_argument: None,
                    })
                    .collect();
                (None, rest)
            } else if typed.map_construction(id).is_some() {
                (None, Vec::new())
            } else if let Some(found) = typed.map_put(id) {
                let rest = vec![operand(found.key(), Value), operand(found.value(), Value)];
                (Some(operand(found.receiver(), Inout)), rest)
            } else if let Some(found) = typed.map_get(id) {
                (
                    Some(operand(found.receiver(), Borrow)),
                    vec![operand(found.key(), Borrow)],
                )
            } else if let Some(found) = typed.map_require_value(id) {
                // Guide 12：`requireValue(key): borrow V from this` 交出借用结果，只在其延续已投影的
                // 位置（借用局部初值）放行；其余延续由前端以 L0163/L0164 限制，报告范围外。
                if self.allowed_borrow_call != Some(found.expression().expression()) {
                    return Err("general: borrowed call result outside a proven return".into());
                }
                (
                    Some(operand(found.receiver(), Borrow)),
                    vec![operand(found.key(), Borrow)],
                )
            } else if let Some(found) = typed.map_contains(id) {
                (
                    Some(operand(found.receiver(), Borrow)),
                    vec![operand(found.key(), Borrow)],
                )
            } else if let Some(found) = typed.map_with_value(id) {
                // Guide 12：`withValue(key, action)` 借用 receiver 与 key，存在时同步调用 action；
                // action 按 Borrow 实参交给立即执行 lambda 的投影，其捕获在调用期间与 receiver 同时生效。
                (
                    Some(operand(found.receiver(), Borrow)),
                    vec![
                        operand(found.key(), Borrow),
                        operand(found.action(), Borrow),
                    ],
                )
            } else if let Some(found) = typed.map_remove(id) {
                (
                    Some(operand(found.receiver(), Inout)),
                    vec![operand(found.key(), Borrow)],
                )
            } else if let Some(found) = typed.container_append(id) {
                (
                    Some(operand(found.receiver(), Inout)),
                    vec![operand(found.element(), Value)],
                )
            } else if let Some(found) = typed.container_clear(id) {
                (Some(operand(found.receiver(), Inout)), Vec::new())
            } else if let Some(found) = typed.container_remove_at(id) {
                // 与 Unit 调用合同一致，removeAt、insertAt、swap 的 Int 下标按值复制，
                // 不应把取值时的元素借用保留到 receiver 激活。
                (
                    Some(operand(found.receiver(), Inout)),
                    vec![operand(found.index(), Value)],
                )
            } else if let Some(found) = typed.container_remove_last(id) {
                (Some(operand(found.receiver(), Inout)), Vec::new())
            } else if let Some(found) = typed.container_remove_first(id) {
                (Some(operand(found.receiver(), Inout)), Vec::new())
            } else if let Some(found) = typed.container_insert_at(id) {
                let rest = vec![
                    operand(found.index(), Value),
                    operand(found.element(), Value),
                ];
                (Some(operand(found.receiver(), Inout)), rest)
            } else if let Some(found) = typed.container_swap(id) {
                let rest = vec![
                    operand(found.first_index(), Value),
                    operand(found.second_index(), Value),
                ];
                (Some(operand(found.receiver(), Inout)), rest)
            } else if let Some(found) = typed.string_operation(id) {
                if found.result_mode() != Value {
                    return Err("general: string operation without an owned result".into());
                }
                (
                    Some(operand(found.receiver(), found.receiver_mode())),
                    Vec::new(),
                )
            } else if let Some(receiver) = typed.box_unbox_receiver(id) {
                // Guide 11：`unbox()` 消费 Box 并把载荷所有权交给结果，其后使用原 box 报 L0131。
                (Some(operand(receiver, Value)), Vec::new())
            } else if let Some(receiver) = typed.thread_join_receiver(id) {
                // Guide 13：`join()` 是 own receiver，消费 handle 并交付 body 结果；无实参。
                (Some(operand(receiver, Value)), Vec::new())
            } else if let Some(found) = typed.map_consume(id) {
                // Guide 12：`consume()` 整体移交 owned 本地根，源 binding 之后不可用；形参、
                // 字段、临时值等其他 receiver 由前端拒绝（L0130、L0132），报告范围外。括号透明
                // （Guide 10），按内部名称判定。
                let receiver = self.ungroup(found.receiver().expression())?;
                if !matches!(self.name(receiver)?,
                    Some(Val::Place(local, _)) if local >= self.parameters)
                {
                    return Err("general: consume of a receiver other than an owned local".into());
                }
                (Some(operand(found.receiver(), Value)), Vec::new())
            } else if let Some(found) = typed.integer_operation(id) {
                // Guide 04：整数操作数求值一次，按值复制；字段的读取沿用字段名上的诊断位置。checked
                // 运算的另一操作数是实参；`Char(code)` 的被转换值（事实中的 receiver）是语法实参。
                let receiver = operand(found.receiver(), Value);
                let argument = found.argument().map(|argument| operand(argument, Value));
                if arguments
                    .iter()
                    .any(|a| a.value == found.receiver().expression())
                {
                    (None, std::iter::once(receiver).chain(argument).collect())
                } else {
                    (Some(receiver), argument.into_iter().collect())
                }
            } else if let Some(found) = typed.rc_operation(id) {
                if found.kind() != RcOperationKind::Share {
                    return Err("general: rc operation other than share".into());
                }
                (Some(operand(found.receiver(), Borrow)), Vec::new())
            } else {
                return Ok(None);
            };
        // 实参必须与语法实参逐一按源码顺序对应，不能有被事实遗漏而静默丢弃的实参。
        let syntax: Vec<ExpressionId> = arguments.iter().map(|argument| argument.value).collect();
        let covered: Vec<ExpressionId> = rest.iter().map(|operand| operand.value).collect();
        if syntax != covered
            || arguments
                .iter()
                .any(|argument| argument.mode_marker.is_some())
        {
            return Err("general: intrinsic arguments differ from its fact".into());
        }
        let receiver = receiver.map(|receiver| Operand {
            two_phase: true,
            ..receiver
        });
        Ok(Some(receiver.into_iter().chain(rest).collect()))
    }
}
