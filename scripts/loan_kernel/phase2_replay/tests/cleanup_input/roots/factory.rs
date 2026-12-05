//! 从实际调用目标读取工厂的输出和正常返回的资源构造。
use super::{BlockId, Local, Op, Outputs, Slots, Source, Span, Step, bytes};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SymbolKind,
    parser::{
        Expression, FunctionBody, FunctionForm, Item, NameMarker, ParameterModeMarker,
        ValueParameter,
    },
    type_checking::{
        CallableResultSource, ExpressionCategory, ParameterMode, UnitCallDescriptor,
        UnitCallTarget, UnitTypeId, UnitTypeRefId,
    },
};

impl Source<'_> {
    /// 工厂体中的打印与移交发生在调用方覆盖目标槽之前。
    pub(super) fn factory(
        &self,
        expr: ExpressionId,
        slots: &mut Slots,
        block_id: BlockId,
        steps: &mut Vec<Step>,
        outputs: &mut Outputs,
    ) -> Result<(UnitTypeId, Span), String> {
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = self.expression(expr)?.payload()
        else {
            return Err("expected a direct factory call".into());
        };
        if !type_arguments.is_empty()
            || !matches!(self.expression(*callee)?.payload(), Expression::Name)
        {
            return Err("requires a direct factory call".into());
        }
        let call = self
            .typed
            .call(self.id(expr))
            .ok_or("missing resolved factory call")?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return Err("expected a source factory".into());
        };
        let decl = self
            .names
            .index()
            .declarations()
            .get(target.index())
            .filter(|d| d.source_unit() == self.unit && d.kind() == SymbolKind::Function)
            .ok_or("expected a top-level factory in the selected source")?;
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    type_ref,
                    result_source: None,
                    body: FunctionBody::Block(block),
                    ..
                },
            ..
        } = self.item(decl.root())?
        else {
            return Err("expected a factory with an owned result and a block body".into());
        };
        let ty = call.return_type();
        if !type_parameters.is_empty()
            || call.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || self
                .typed
                .type_ref_type(UnitTypeRefId::new(self.unit, *type_ref))
                != Some(ty)
            || self.typed.expression_type(self.id(expr)) != Some(ty)
        {
            return Err("factory must return an owned value of its exact declared type".into());
        }
        let [prefix @ .., last] = self.block(*block)? else {
            return Err("factory needs a final return".into());
        };
        let formal = match (arguments.as_slice(), parameters.as_slice()) {
            ([], []) => None,
            ([_], [param]) => Some(self.enter_factory(expr, call, param, slots, steps)?),
            _ => return Err("expected a zero-argument factory or a single Own handoff".into()),
        };
        let mut consumed = false;
        for &statement in prefix {
            let expression = self.expr_statement(statement)?;
            if let Some(op) = self.call_step(expression, slots, block_id, steps.len(), outputs)? {
                if consumed
                    || !matches!(&op, Op::CallUnit { arguments, .. }
                    if matches!(arguments.as_slice(), [arg] if Some(arg.local) == formal))
                {
                    return Err("factory sink must consume its own formal exactly once".into());
                }
                steps.push(Step {
                    op,
                    span: bytes(self.expression(expression)?.span()),
                });
                consumed = true;
            }
        }
        if formal.is_some() && !consumed {
            return Err("factory did not hand its Own formal to the sink".into());
        }
        let Expression::Return {
            keyword_span,
            value: Some(value),
        } = self.expression(self.expr_statement(*last)?)?.payload()
        else {
            return Err("factory must end with a returned construction".into());
        };
        let (constructed, literal) = self.constructor(*value)?;
        if constructed != ty {
            return Err("returned constructor differs from the factory result type".into());
        }
        if let Some(local) = formal {
            steps.push(Step {
                op: Op::StorageDead(local),
                span: bytes(*keyword_span),
            });
        }
        Ok((ty, literal))
    }

    fn enter_factory(
        &self,
        expr: ExpressionId,
        call: &UnitCallDescriptor,
        parameter: &ValueParameter,
        slots: &mut Slots,
        steps: &mut Vec<Step>,
    ) -> Result<usize, String> {
        let operand = self.direct_operand(expr)?;
        let (from, ty) = self.local(operand, slots)?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return Err("expected a source factory".into());
        };
        let signature = self
            .typed
            .signatures()
            .declaration(target)
            .and_then(|decl| decl.callable())
            .ok_or("missing selected factory signature")?;
        let ([arg], [formal], NameMarker::Present(name)) =
            (call.arguments(), signature.parameters(), parameter.name)
        else {
            return Err("missing factory parameter binding".into());
        };
        let symbol = self.symbol_at(name, SymbolKind::ValueParameter)?;
        if !matches!(parameter.mode_marker, Some(ParameterModeMarker::Own(_)))
            || formal.symbol() != Some(symbol)
            || formal.span() != parameter.span
            || self.typed.symbol_type(symbol) != Some(ty)
            || formal.ty() != ty
            || formal.mode() != ParameterMode::Value
            || arg.mode() != ParameterMode::Value
            || arg.parameter_type() != ty
            || arg.argument_index() != 0
            || arg.parameter_index() != 0
            || arg.crosses_thread()
            || arg.category() != ExpressionCategory::Place
            || call.return_type() != ty
        {
            return Err("expected an exact whole-root Own operand for the factory formal".into());
        }
        let slot_ty = slots.locals[from].1.ty;
        let to = super::intern(
            &mut slots.locals,
            symbol,
            Local {
                ty: slot_ty,
                mutable: false,
                scoped: true,
            },
        );
        steps.push(Step {
            op: Op::StorageLive(to),
            span: bytes(name),
        });
        steps.push(Step {
            op: Op::BindOwn { from, to },
            span: bytes(self.expression(operand)?.span()),
        });
        Ok(to)
    }
}
