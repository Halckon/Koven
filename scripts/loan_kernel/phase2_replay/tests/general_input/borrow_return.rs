//! 借用返回函数体（跨语句借用 P1）：`: borrow T from p` 的返回值只是对 Borrow 形参 `p` 的共享读取。
//!
//! 来源合同（L0162/L0164）由前端判定，根级内核不表达。投影只承认前端可证明来源的形状的子集：
//! 返回值是根恰为 `p` 的字段链，或把这样的字段链交给被调函数 `from` 位置的单层借用调用。
//! 其余返回值一律报告范围外，不当作读取，否则前端拒绝的来源会被内核接受。
use super::Builder;
use crate::host::bytes;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    parser::{
        BorrowReturnSource, Expression, FunctionResultSource, NameMarker, ParameterModeMarker,
        ValueParameter,
    },
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, UnitAggregateProjectionKind, UnitTypeId,
        UnitTypeRefId,
    },
};

/// 已解析的借用返回合同：来源形参与声明的结果类型。
#[derive(Clone, Copy)]
pub(super) struct BorrowReturn {
    source: UnitSymbolId,
    ty: UnitTypeId,
}

impl Builder<'_> {
    /// 解析 `borrow T from p`。只接受 Borrow 模式的具名形参；receiver、Inout/Own 来源与
    /// 新 carrier 结果报告范围外。
    pub(super) fn borrow_return_contract(
        &self,
        result: FunctionResultSource,
        type_ref: lang_frontend::ast::TypeRefId,
        parameters: &[ValueParameter],
        text: &str,
    ) -> Result<BorrowReturn, String> {
        let FunctionResultSource::Borrow(syntax) = result else {
            return Err("general: function with a carrier result".into());
        };
        let BorrowReturnSource::Parameter(NameMarker::Present(name)) = syntax.source else {
            return Err("general: borrowed result from the receiver".into());
        };
        // 与前端一致，按源码拼写把 `from` 名称对应到形参。
        let text = |span| {
            let at = bytes(span);
            &text[at.start..at.end]
        };
        let parameter = parameters
            .iter()
            .find(|p| matches!(p.name, NameMarker::Present(at) if text(at) == text(name)))
            .ok_or("general: borrowed result from an unknown parameter")?;
        if !matches!(
            parameter.mode_marker,
            None | Some(ParameterModeMarker::Borrow(_))
        ) {
            return Err("general: borrowed result from an own or inout parameter".into());
        }
        let NameMarker::Present(at) = parameter.name else {
            unreachable!("上面只匹配具名形参");
        };
        let source = self.src.symbol_at(at, SymbolKind::ValueParameter)?;
        let ty = self
            .src
            .typed
            .type_ref_type(UnitTypeRefId::new(self.src.unit, type_ref))
            .ok_or("general: unresolved borrowed result type")?;
        Ok(BorrowReturn { source, ty })
    }

    /// 投影一个返回值：普通函数整值交付，借用返回函数只读取已证明的来源。
    pub(super) fn returned(&mut self, expr: ExpressionId) -> Result<(), String> {
        let Some(contract) = self.borrow_return else {
            return self.consume(expr);
        };
        // 类型不同即需要可空转换，前端以 L0162 拒绝（不存在已有的可空存储可借）。
        if self.src.typed.expression_type(self.src.id(expr)) != Some(contract.ty) {
            return Err("general: borrowed result needs a conversion".into());
        }
        let inner = self.ungroup(expr)?;
        let is_call = matches!(
            self.src.expression(inner)?.payload(),
            Expression::Call { .. }
        );
        let proven = if is_call {
            self.forwards_source(inner, contract)?
        } else {
            self.rooted_at(expr, contract.source)?
        };
        if !proven {
            return Err("general: borrowed result without a proven source".into());
        }
        // 只放行这一个调用；它的其余实参里若再有借用调用，仍按范围外处理（前端 L0163/L0164）。
        self.allowed_borrow_call = is_call.then_some(inner);
        let read = self.read_expr(expr);
        self.allowed_borrow_call = None;
        read
    }

    fn ungroup(&self, mut expr: ExpressionId) -> Result<ExpressionId, String> {
        while let Expression::Group { expression } = self.src.expression(expr)?.payload() {
            expr = *expression;
        }
        Ok(expr)
    }

    /// 表达式是否为根恰为 `source` 的名称或字段链（括号透明）。元素下标、调用结果的成员与
    /// 遮蔽形参的同名局部都不算。
    fn rooted_at(&self, expr: ExpressionId, source: UnitSymbolId) -> Result<bool, String> {
        let Some(root) = self.chain_root(expr)? else {
            return Ok(false);
        };
        let refs = self
            .src
            .names
            .references_at(self.src.unit, self.src.expression(root)?.span());
        Ok(matches!(refs, [reference]
            if reference.target() == &UnitReferenceTarget::Symbol(source)))
    }

    /// 名称或字段链（括号透明）的根名称表达式；其他形状返回 None。
    fn chain_root(&self, expr: ExpressionId) -> Result<Option<ExpressionId>, String> {
        let expr = self.ungroup(expr)?;
        match self.src.expression(expr)?.payload() {
            Expression::Name => Ok(Some(expr)),
            Expression::Member { receiver, .. }
                if self
                    .src
                    .typed
                    .aggregate_projection(self.src.id(expr))
                    .is_some_and(|p| p.kind() == UnitAggregateProjectionKind::Field) =>
            {
                self.chain_root(*receiver)
            }
            _ => Ok(None),
        }
    }

    /// 借用调用是否把根为 `source` 的字段链原样交给被调函数 `from` 位置的形参。
    fn forwards_source(&self, call: ExpressionId, contract: BorrowReturn) -> Result<bool, String> {
        match self.borrow_call_source(call)? {
            Some(argument) => self.rooted_at(argument, contract.source),
            None => Ok(false),
        }
    }

    /// 普通函数中作为 Borrow 实参的借用调用：被调函数 `from` 位置的实参为字段链时，返回该调用
    /// 与链的根名称。前端规定来源在外层调用期间保持借用（n1、n2），调用方据此把根作为外层调用的
    /// 共享借用保留。借用返回函数体内前端拒绝这种用法（L0164），不予承认。
    pub(super) fn borrow_argument(
        &self,
        expr: ExpressionId,
    ) -> Result<Option<(ExpressionId, ExpressionId)>, String> {
        if self.borrow_return.is_some() {
            return Ok(None);
        }
        let call = self.ungroup(expr)?;
        if !matches!(
            self.src.expression(call)?.payload(),
            Expression::Call { .. }
        ) {
            return Ok(None);
        }
        let Some(argument) = self.borrow_call_source(call)? else {
            return Ok(None);
        };
        Ok(self.chain_root(argument)?.map(|root| (call, root)))
    }

    /// 借用调用 `from` 位置的实参。被调函数以 receiver 为来源、带 `&` 标记或需要可空转换的
    /// 实参都不承认。
    fn borrow_call_source(&self, call: ExpressionId) -> Result<Option<ExpressionId>, String> {
        let Some(facts) = self.src.typed.call(self.src.id(call)) else {
            return Ok(None);
        };
        let CallableResultSource::Borrow(callee) = facts.result_source() else {
            return Ok(None);
        };
        let BorrowReturnOrigin::Parameter(index) = callee.origin() else {
            return Ok(None);
        };
        let Expression::Call { arguments, .. } = self.src.expression(call)?.payload() else {
            unreachable!("调用方已匹配 Call");
        };
        let Some(binding) = facts
            .arguments()
            .iter()
            .find(|binding| binding.parameter_index() == index)
        else {
            return Ok(None);
        };
        let Some(argument) = arguments.get(binding.argument_index()) else {
            return Ok(None);
        };
        let ty = self.src.typed.expression_type(self.src.id(argument.value));
        Ok(
            (argument.mode_marker.is_none() && ty == Some(binding.parameter_type()))
                .then_some(argument.value),
        )
    }
}
