//! 借用返回函数体（跨语句借用 P1）：`: borrow T from p` 的返回值只是对 Borrow 形参 `p` 的共享读取。
//!
//! 来源合同（L0162/L0164）由前端判定，根级内核不表达。投影只承认前端可证明来源的形状的子集：
//! 返回值是根恰为 `p` 的字段链，或把这样的字段链交给被调函数 `from` 位置的单层借用调用。
//! 其余返回值一律报告范围外，不当作读取，否则前端拒绝的来源会被内核接受。
use super::{Builder, Val};
use crate::host::bytes;
use koven_offline_kernel::input::Root;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    parser::{
        BorrowReturnSource, Expression, FunctionResultSource, NameMarker, ParameterModeMarker,
        PrefixOperator, Statement, ValueParameter,
    },
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, Copyability, ParameterMode,
        UnitAggregateProjectionKind, UnitCallDescriptor, UnitCallReceiverOrigin, UnitCallTarget,
        UnitTypeId, UnitTypeKind, UnitTypeRefId,
    },
};

/// 作 Borrow 实参的借用调用（见 `borrow_argument`）。
pub(super) struct BorrowArgument {
    pub(super) call: ExpressionId,
    /// 来源字段链的根名称与字段链本身。
    pub(super) root: ExpressionId,
    pub(super) chain: ExpressionId,
    /// Copyable 结果交给其可空类型的形参：转换时复制，借用随即结束，不保留来源。
    pub(super) copies: bool,
}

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

    pub(super) fn ungroup(&self, mut expr: ExpressionId) -> Result<ExpressionId, String> {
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
    pub(super) fn chain_root(&self, expr: ExpressionId) -> Result<Option<ExpressionId>, String> {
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

    /// 作为一般调用 `outer` 的 Borrow 实参（形参类型 `parameter`）的借用调用：满足前端准入条件的
    /// 保守子集时，返回该调用、其 `from` 实参字段链的根名称与字段链本身。调用方把根（或一级字段）作为外层调用的共享借用
    /// 保留到调用结束（前端 n1、n2）。条件取自前端 `borrow_call_argument` 与
    /// `AdmissionIndex::allows`：函数体为直线（见 `straight_function`）；外层调用结果为 owned、
    /// 无 receiver（调用方判定）；外层调用内没有 `!!`、一元负号或 Nothing 类型的表达式；实参无需
    /// 类型转换（Copyable 结果交给其可空类型的形参除外：前端 `copies`，转换时复制）；内层调用指向
    /// 源码声明，没有 receiver 与 Inout 实参（carrier 调用的 receiver 来源除外）；来源根不是 Inout
    /// 形参。
    pub(super) fn borrow_argument(
        &self,
        expr: ExpressionId,
        outer: ExpressionId,
        parameter: UnitTypeId,
    ) -> Result<Option<BorrowArgument>, String> {
        if !self.straight {
            return Ok(None);
        }
        let call = self.ungroup(expr)?;
        let Some(inner) = self.src.typed.call(self.src.id(call)) else {
            return Ok(None);
        };
        // carrier 调用（Guide 12 N1a）的来源可以是 receiver，被调方可以是标准库声明。
        let carrier = self.carrier_source(call)?;
        let actual = self.src.typed.expression_type(self.src.id(expr));
        let copies = actual.is_some_and(|actual| {
            self.src.typed.copyability(actual) == Copyability::Copyable
                && matches!(self.src.typed.types().get(parameter),
                    Some(UnitTypeKind::Nullable(inner)) if *inner == actual)
        });
        if actual != Some(parameter) && !copies
            || carrier.is_none() && inner.receiver().is_some()
            || !matches!(
                inner.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            )
            || inner
                .arguments()
                .iter()
                .any(|argument| argument.mode() == ParameterMode::Inout)
            || self.blocks_borrow_argument(outer)?
        {
            return Ok(None);
        }
        let argument = match carrier {
            Some(source) => Some(source),
            None => self.borrow_call_source(call)?,
        };
        let Some(argument) = argument else {
            return Ok(None);
        };
        let Some(root) = self.chain_root(argument)? else {
            return Ok(None);
        };
        // 前端 `borrow_call_source_supported`：根为独占绑定（Inout 形参）时不放行。
        let refs = self
            .src
            .names
            .references_at(self.src.unit, self.src.expression(root)?.span());
        let direct = refs.iter().any(|reference| {
            matches!(reference.target(),
                UnitReferenceTarget::Symbol(symbol) if self.inout_parameters.contains(symbol))
        });
        // 前端先把借用局部换成其规范来源（`canonical_borrow_place`）再判定：借用局部的根槽是 Inout
        // 形参（独占根）时同样不放行。
        let through_loan = matches!(self.name(root)?,
            Some(Val::Loan(loan, _)) if self.locals[self.loans[loan].root].root == Root::Exclusive);
        let exclusive = direct || through_loan;
        Ok((!exclusive).then_some(BorrowArgument {
            call,
            root,
            chain: argument,
            copies,
        }))
    }

    /// 外层调用内是否有 `!!`、一元负号或 Nothing 类型的表达式（前端 `AdmissionIndex` 的阻断）。
    fn blocks_borrow_argument(&self, outer: ExpressionId) -> Result<bool, String> {
        let span = self.src.expression(outer)?.span();
        let nothing = self.src.builtin(BuiltinType::Nothing)?;
        Ok(self.src.ast.expressions().iter().any(|(id, node)| {
            let inner = node.span();
            span.start() <= inner.start()
                && inner.end() <= span.end()
                && (matches!(
                    node.payload(),
                    Expression::NonNullAssert { .. }
                        | Expression::Prefix {
                            operator: PrefixOperator::Minus,
                            ..
                        }
                ) || self.src.typed.expression_type(self.src.id(id)) == Some(nothing))
        }))
    }

    /// 函数体是否为前端意义上的直线：函数区间内没有 `if`、`when`、`return`、二元运算与循环。
    /// 前端以包含调用的最内层函数为准；投影只处理顶层函数，按整个函数区间判断只会更严。
    pub(super) fn straight_function(&self) -> Result<bool, String> {
        let within = |inner: lang_frontend::source::Span| {
            self.span.start <= inner.start() && inner.end() <= self.span.end
        };
        let branching = self.src.ast.expressions().iter().any(|(_, node)| {
            within(node.span())
                && matches!(
                    node.payload(),
                    Expression::If { .. }
                        | Expression::When { .. }
                        | Expression::Return { .. }
                        | Expression::Binary { .. }
                )
        });
        let looping = self.src.ast.statements().iter().any(|(_, node)| {
            within(node.span())
                && matches!(
                    node.payload(),
                    Statement::While { .. } | Statement::For { .. } | Statement::Loop { .. }
                )
        });
        Ok(!branching && !looping)
    }

    /// 被整体跳过、不逐项投影的子树（不触及跟踪值的表达式 `if`/`when` 与 lambda）中若有借用
    /// 结果调用，前端会按其用途报 L0163/L0164，投影无法核对，报告范围外。
    pub(super) fn reject_hidden_borrow_calls(&self, expr: ExpressionId) -> Result<(), String> {
        let span = self.src.expression(expr)?.span();
        let hidden = self.src.ast.expressions().iter().any(|(id, node)| {
            let inner = node.span();
            span.start() <= inner.start()
                && inner.end() <= span.end()
                && self.src.typed.call(self.src.id(id)).is_some_and(|call| {
                    !matches!(call.result_source(), CallableResultSource::Owned)
                })
        });
        if hidden {
            return Err("general: borrowed call result outside a proven return".into());
        }
        Ok(())
    }

    /// carrier 调用（Guide 12 N1a）的来源表达式：合同的唯一来源是形参时取对应实参（带 `&` 或需要
    /// 转换的不承认），是 receiver 时取 receiver 表达式。非 carrier 调用返回 None。
    pub(super) fn carrier_source(
        &self,
        call: ExpressionId,
    ) -> Result<Option<ExpressionId>, String> {
        let Some(facts) = self.src.typed.call(self.src.id(call)) else {
            return Ok(None);
        };
        let CallableResultSource::Carrier(contract) = facts.result_source() else {
            return Ok(None);
        };
        match contract.origin() {
            BorrowReturnOrigin::Receiver => {
                Ok(facts
                    .receiver()
                    .and_then(|receiver| match receiver.origin() {
                        UnitCallReceiverOrigin::Expression(expr) => Some(expr.expression()),
                        _ => None,
                    }))
            }
            BorrowReturnOrigin::Parameter(index) => self.parameter_source(call, facts, index),
        }
    }

    /// 借用调用 `from` 位置的实参。被调函数以 receiver 为来源、带 `&` 标记或需要可空转换的
    /// 实参都不承认。
    pub(super) fn borrow_call_source(
        &self,
        call: ExpressionId,
    ) -> Result<Option<ExpressionId>, String> {
        let Some(facts) = self.src.typed.call(self.src.id(call)) else {
            return Ok(None);
        };
        let CallableResultSource::Borrow(callee) = facts.result_source() else {
            return Ok(None);
        };
        let BorrowReturnOrigin::Parameter(index) = callee.origin() else {
            return Ok(None);
        };
        self.parameter_source(call, facts, index)
    }

    /// 调用中绑定到第 `index` 个形参的实参表达式；带 `&` 标记或需要类型转换时为 None。
    fn parameter_source(
        &self,
        call: ExpressionId,
        facts: &UnitCallDescriptor,
        index: usize,
    ) -> Result<Option<ExpressionId>, String> {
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
