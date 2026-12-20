//! 从同文件静态目标的签名和函数体读取回调点。按实际参数映射追到函数值形参，
//! 只接受直接调用序列，或对同一个 Int 形参按严格递增阈值守卫的调用序列。
use super::{Builder, UNPROVEN, bytes};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitSymbolId,
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, Item, LiteralKind, Statement,
        VariableKind,
    },
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, integer_literal_magnitude},
};
use lang_frontend_kernel::input::{BorrowId, Edge, Op, Span};

pub(super) struct Site {
    guard: Option<Span>,
    call: Span,
}

impl Builder<'_> {
    /// 除所选闭包以外只允许无需跟踪的整数名称。各实参无副作用，且无需转换。
    pub(super) fn callback_sites(
        &self,
        expression: ExpressionId,
        selected: UnitSymbolId,
    ) -> Result<Vec<Site>, String> {
        let node = self.src.expression(expression)?;
        let Expression::Call {
            callee, arguments, ..
        } = node.payload()
        else {
            return Err(UNPROVEN.into());
        };
        let typed = self.src.typed;
        let call = typed.call(self.src.id(expression)).ok_or(UNPROVEN)?;
        if call.receiver().is_some()
            || call.return_type() != self.src.builtin(BuiltinType::Unit)?
            || !matches!(self.src.expression(*callee)?.payload(), Expression::Name)
        {
            return Err(UNPROVEN.into());
        }
        if call.target() == UnitCallTarget::FunctionValue
            && self.symbol_of(*callee)? == Some(selected)
            && arguments.is_empty()
        {
            return Ok(vec![Site {
                guard: None,
                call: bytes(node.span()),
            }]);
        }
        let UnitCallTarget::Declaration(target) = call.target() else {
            return Err(UNPROVEN.into());
        };
        let decl = self
            .src
            .names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == target && d.source_unit() == self.src.unit)
            .ok_or(UNPROVEN)?;
        let signature = typed
            .signatures()
            .declaration(target)
            .and_then(|s| s.callable())
            .ok_or(UNPROVEN)?;
        if !signature.type_parameters().is_empty()
            || signature.parameters().len() != arguments.len()
            || arguments.len() != call.arguments().len()
        {
            return Err(UNPROVEN.into());
        }
        let mut action = None;
        let mut count = None;
        for (index, (arg, binding)) in arguments.iter().zip(call.arguments()).enumerate() {
            let param = signature
                .parameters()
                .get(binding.parameter_index())
                .ok_or(UNPROVEN)?;
            let symbol = param.symbol().ok_or(UNPROVEN)?;
            if binding.argument_index() != index
                || binding.mode() != ParameterMode::Borrow
                || param.mode() != binding.mode()
                || binding.crosses_thread()
                || arg.mode_marker.is_some()
                || binding.parameter_type() != param.ty()
                || typed.expression_type(self.src.id(arg.value)) != Some(param.ty())
            {
                return Err(UNPROVEN.into());
            }
            let actual = self.symbol_of(arg.value)?.ok_or(UNPROVEN)?;
            if actual == selected && action.is_none() {
                action = Some(symbol);
            } else if param.ty() == self.src.builtin(BuiltinType::Int)?
                && count.is_none()
                && !self.touches(arg.value)?
            {
                count = Some(symbol);
            } else {
                return Err(UNPROVEN.into());
            }
        }
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(block),
                    ..
                }
                | FunctionForm::ImplicitUnitBlock(block),
            ..
        } = self.src.item(decl.root())?
        else {
            return Err(UNPROVEN.into());
        };
        let action = action.ok_or(UNPROVEN)?;
        let mut sites = Vec::new();
        let mut previous = None;
        for &statement in self.src.block(*block)? {
            let (guard, invocation) = if let Statement::Expression { expression } =
                *self.src.statement(statement)?.payload()
                && let Expression::If {
                    condition,
                    then_branch,
                    else_branch: None,
                    ..
                } = *self.src.expression(expression)?.payload()
            {
                let limit = self.guard_limit(condition, count.ok_or(UNPROVEN)?)?;
                if previous.is_some_and(|prev| limit <= prev) {
                    return Err(UNPROVEN.into());
                }
                previous = Some(limit);
                let (Statement::ControlBody { elements } | Statement::Block { elements }) =
                    self.src.statement(then_branch)?.payload()
                else {
                    return Err(UNPROVEN.into());
                };
                let [only] = elements.as_slice() else {
                    return Err(UNPROVEN.into());
                };
                (Some(bytes(self.src.expression(condition)?.span())), *only)
            } else {
                // 无条件前缀会执行；有守卫之后不能再有无条件调用。
                if previous.is_some() {
                    return Err(UNPROVEN.into());
                }
                (None, statement)
            };
            sites.push(Site {
                guard,
                call: self.action_call(invocation, action)?,
            });
        }
        Ok(sites)
    }

    fn guard_limit(&self, condition: ExpressionId, count: UnitSymbolId) -> Result<u128, String> {
        let Expression::Binary {
            operator: BinaryOperator::Greater,
            left,
            right,
            ..
        } = *self.src.expression(condition)?.payload()
        else {
            return Err(UNPROVEN.into());
        };
        let literal = self.src.expression(right)?;
        let Expression::Literal(LiteralKind::Integer(kind)) = *literal.payload() else {
            return Err(UNPROVEN.into());
        };
        if self.symbol_of(left)? != Some(count) {
            return Err(UNPROVEN.into());
        }
        let at = literal.span();
        let text = self.text.get(at.start()..at.end()).ok_or(UNPROVEN)?;
        integer_literal_magnitude(text, kind)
            .filter(|n| *n < i32::MAX as u128)
            .ok_or_else(|| UNPROVEN.into())
    }

    fn action_call(&self, statement: StatementId, action: UnitSymbolId) -> Result<Span, String> {
        let site = match *self.src.statement(statement)?.payload() {
            Statement::Expression { expression } => expression,
            Statement::LocalVariable { declaration } => {
                let Item::Variable {
                    kind: VariableKind::Val,
                    initializer,
                    ..
                } = self.src.item(declaration)?
                else {
                    return Err(UNPROVEN.into());
                };
                *initializer
            }
            _ => return Err(UNPROVEN.into()),
        };
        let node = self.src.expression(site)?;
        let Expression::Call {
            callee, arguments, ..
        } = node.payload()
        else {
            return Err(UNPROVEN.into());
        };
        let call = self.src.typed.call(self.src.id(site)).ok_or(UNPROVEN)?;
        if call.target() != UnitCallTarget::FunctionValue
            || self.symbol_of(*callee)? != Some(action)
            || !arguments.is_empty()
        {
            return Err(UNPROVEN.into());
        }
        Ok(bytes(node.span()))
    }

    /// 同一整数未被改写。前一个条件为假时，后面更严格的条件都为假，直接到归还点。
    pub(super) fn callback_paths(&mut self, sites: &[Site], call: BorrowId, capture: BorrowId) {
        let done = self.block();
        for site in sites {
            if let Some(condition) = site.guard {
                let (guard, invoke) = (self.block(), self.block());
                self.finish(Edge::Goto(guard));
                self.current = guard;
                self.blocks[guard].span = condition;
                self.finish(Edge::Branch(invoke, done));
                self.current = invoke;
            }
            self.push(Op::BorrowUse(call), site.call);
            self.push(Op::BorrowUse(capture), site.call);
        }
        self.finish(Edge::Goto(done));
        self.current = done;
    }
}
