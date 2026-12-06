//! 从实际调用目标读取工厂的打印及返回资源的来源。
use super::{Argument, BlockId, Local, Op, Outputs, SlotKey, Slots, Source, Span, Step, bytes};
use koven_offline_kernel::cleanup::ResourceId;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::SymbolKind,
    parser::{
        Expression, FunctionBody, FunctionForm, Item, NameMarker, ParameterModeMarker, Statement,
        ValueParameter, VariableKind,
    },
    type_checking::{
        CallableResultSource, ExpressionCategory, ParameterMode, UnitCallDescriptor,
        UnitCallTarget, UnitTypeId, UnitTypeRefId,
    },
};

pub(super) enum ResultValue {
    Fresh(UnitTypeId, Span),
    Returned(Argument),
    Restored,
}

impl Source<'_> {
    /// 读取工厂返回值。调用方在工厂各具名槽关闭后提交赋值。
    pub(super) fn factory(
        &self,
        expr: ExpressionId,
        target_local: usize,
        slots: &mut Slots,
        block_id: BlockId,
        steps: &mut Vec<Step>,
        outputs: &mut Outputs,
    ) -> Result<ResultValue, String> {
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
        let binding = match (arguments.as_slice(), parameters.as_slice()) {
            ([], []) => None,
            ([_], [param]) => Some(self.enter_factory(expr, call, param, slots, steps)?),
            _ => return Err("expected a zero-argument factory or a single Own handoff".into()),
        };
        let formal = binding.map(|(_, formal)| formal);
        let (locals, consumed) =
            self.factory_prefix(prefix, formal, slots, block_id, steps, outputs)?;
        let exit = self.expression(self.expr_statement(*last)?)?;
        let Expression::Return {
            keyword_span,
            value: Some(value),
        } = exit.payload()
        else {
            return Err("factory must end with a direct return".into());
        };
        let retained = binding.filter(|_| !consumed);
        let result = if !locals.is_empty() || retained.is_some() {
            let source = self.assignment_operand(*value, slots, ty)?;
            let returned_argument = retained
                .filter(|(_, formal)| source.local == *formal)
                .map(|(actual, _)| actual);
            if returned_argument.is_none() && !locals.contains(&source.local) {
                return Err(
                    "factory must return a constructed local or its untouched formal".into(),
                );
            }
            // 只有无局部的同槽归还可以直接移回；其他返回值须等工厂退出后再赋值。
            if locals.is_empty() && returned_argument == Some(target_local) {
                steps.push(Step {
                    op: Op::Transfer {
                        from: source.local,
                        to: target_local,
                    },
                    span: source.span,
                });
                ResultValue::Restored
            } else {
                self.return_through_slot(expr, source, slots, steps)?
            }
        } else {
            let (constructed, literal) = self.constructor(*value)?;
            if constructed != ty {
                return Err("returned constructor differs from the factory result type".into());
            }
            ResultValue::Fresh(ty, literal)
        };
        for local in locals.into_iter().rev().chain(formal) {
            steps.push(Step {
                op: Op::StorageDead(local),
                span: bytes(*keyword_span),
            });
        }
        Ok(result)
    }

    /// 返回实例先离开被调方的词法槽，待工厂退出后再覆盖调用方目标。
    fn return_through_slot(
        &self,
        expr: ExpressionId,
        source: Argument,
        slots: &mut Slots,
        steps: &mut Vec<Step>,
    ) -> Result<ResultValue, String> {
        let slot_ty = slots.locals[source.local].1.ty;
        let returned = super::intern(
            &mut slots.locals,
            SlotKey::CallResult(expr),
            Local {
                ty: slot_ty,
                mutable: false,
                scoped: true,
            },
        );
        let call_span = bytes(self.expression(expr)?.span());
        steps.push(Step {
            op: Op::StorageLive(returned),
            span: call_span,
        });
        steps.push(Step {
            op: Op::Transfer {
                from: source.local,
                to: returned,
            },
            span: source.span,
        });
        Ok(ResultValue::Returned(Argument {
            local: returned,
            span: call_span,
        }))
    }

    /// 按源码顺序投影构造、打印和显式消费，保留局部声明顺序供退出时逆序析构。
    fn factory_prefix(
        &self,
        prefix: &[StatementId],
        formal: Option<usize>,
        slots: &mut Slots,
        block_id: BlockId,
        steps: &mut Vec<Step>,
        outputs: &mut Outputs,
    ) -> Result<(Vec<usize>, bool), String> {
        let mut consumed = false;
        let mut locals = Vec::new();
        for &statement in prefix {
            let node = self.statement(statement)?;
            if let Statement::LocalVariable { declaration } = node.payload() {
                let Item::Variable {
                    kind: VariableKind::Val,
                    initializer,
                    ..
                } = self.item(*declaration)?
                else {
                    return Err("factory local must be an owning val".into());
                };
                let (local, super::Initializer::Construct { literal }) =
                    self.declare(*declaration, true, slots)?
                else {
                    return Err("factory local requires direct construction".into());
                };
                steps.push(Step {
                    op: Op::StorageLive(local),
                    span: bytes(node.span()),
                });
                outputs.constructors.insert(
                    ResourceId {
                        block: block_id,
                        init_index: steps.len(),
                    },
                    literal,
                );
                steps.push(Step {
                    op: Op::Init(local),
                    span: bytes(self.expression(*initializer)?.span()),
                });
                locals.push(local);
                continue;
            }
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
        Ok((locals, consumed))
    }

    fn enter_factory(
        &self,
        expr: ExpressionId,
        call: &UnitCallDescriptor,
        parameter: &ValueParameter,
        slots: &mut Slots,
        steps: &mut Vec<Step>,
    ) -> Result<(usize, usize), String> {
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
            SlotKey::Named(symbol),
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
        Ok((from, to))
    }
}
