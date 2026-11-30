//! A direct stateless singleton may retire a borrowed List result and an owned
//! Rc temporary on the same early edge. Shape is not planner authority.
use super::*;
use crate::type_checking::{NominalKind, UnitCallReceiverOrigin};

#[derive(Clone, Copy)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct SingletonPrefix {
    pub factory: UnitExpressionId,
    pub operand: UnitExpressionId,
    pub receiver: UnitExpressionId,
    pub root: UnitSymbolId,
    pub control: ExpressionId,
    pub exit: ExpressionId,
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn singleton_borrow_prefix(
        &self,
        outer: UnitExpressionId,
        operand: UnitExpressionId,
    ) -> Option<SingletonPrefix> {
        if [outer, operand]
            .iter()
            .any(|id| id.source_unit() != self.source_unit)
        {
            return None;
        }
        let call = self.typed.call(outer)?;
        let receiver = call.receiver()?;
        let UnitCallReceiverOrigin::Expression(receiver_id) = receiver.origin() else {
            return None;
        };
        let Expression::Call {
            callee,
            type_arguments,
            arguments,
            ..
        } = self.probe_expression(outer.expression())?
        else {
            return None;
        };
        let [first, second, third] = arguments.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty()
            || arguments
                .iter()
                .any(|arg| arg.named_prefix.is_some() || arg.mode_marker.is_some())
            || !matches!(self.probe_expression(*callee)?,
                Expression::Member { receiver, safe: false, .. }
                    if *receiver == receiver_id.expression())
        {
            return None;
        }
        let [rc, list, scalar] = call.arguments() else {
            return None;
        };
        if self.unit_expression(second.value) != operand
            || receiver.mode() != ParameterMode::Borrow
            || receiver_id.source_unit() != self.source_unit
            || !matches!(call.target(), UnitCallTarget::Symbol(_))
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || !self.builtin_expression(outer.expression(), BuiltinType::Unit)
            || [rc, list, scalar].into_iter().enumerate().any(|(i, m)| {
                m.argument_index() != i || m.parameter_index() != i || m.crosses_thread()
            })
            || rc.mode() != ParameterMode::Borrow
            || list.mode() != ParameterMode::Borrow
            || scalar.mode() == ParameterMode::Inout
            || self.typed.types().get(scalar.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        {
            return None;
        }
        let receiver_node = self
            .parsed
            .ast()
            .expressions()
            .get(receiver_id.expression())
            .ok()?;
        let receiver_symbol = self.reference_symbol(receiver_node.span())?;
        let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(receiver.ty())?
        else {
            return None;
        };
        if !matches!(receiver_node.payload(), Expression::Name)
            || self.symbol_kind(receiver_symbol) != Some(SymbolKind::ObjectValue)
            || self
                .typed
                .signatures()
                .declaration(*declaration)?
                .nominal()?
                .kind()
                != NominalKind::Object
        {
            return None;
        }
        let factory = self.unit_expression(first.value);
        let formed = self.typed.call(factory)?;
        if !matches!(
            self.typed.types().get(rc.parameter_type()),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Rc,
                ..
            })
        ) || !matches!(self.plain_call_arguments(first.value), Some([]))
            || !matches!(formed.target(), UnitCallTarget::Declaration(_))
            || formed.receiver().is_some()
            || formed.aborts()
            || formed.result_source() != CallableResultSource::Owned
            || formed.return_type() != rc.parameter_type()
            || self.typed.expression_type(factory) != Some(rc.parameter_type())
            || self.typed.expression_falls_through(factory) != Some(true)
        {
            return None;
        }
        let list_ty = list.parameter_type();
        let UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::List,
            arguments,
        } = self.typed.types().get(list_ty)?
        else {
            return None;
        };
        let [element] = arguments.as_slice() else {
            return None;
        };
        let [list_source] = self.plain_call_arguments(second.value)? else {
            return None;
        };
        let provider = self.typed.call(operand)?;
        if self.typed.types().get(*element) != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            || !matches!(provider.target(), UnitCallTarget::Declaration(_))
            || provider.receiver().is_some()
            || provider.aborts()
            || provider.return_type() != list_ty
            || !provider
                .borrow_return()
                .is_some_and(|row| row.origin() == BorrowReturnOrigin::Parameter(0))
            || !matches!(self.probe_expression(list_source.value)?, Expression::Name)
            || !matches!(provider.arguments(), [row] if row.argument_index() == 0 && row.parameter_index() == 0
                       && row.mode() == ParameterMode::Borrow && !row.crosses_thread() && row.parameter_type() == list_ty)
            || self.typed.expression_type(operand) != Some(list_ty)
        {
            return None;
        }
        let place = self.place(list_source.value).ok()??;
        let root = place.root();
        if !place.is_root()
            || self.symbol_kind(root) != Some(SymbolKind::Variable)
            || !self.is_move_only_variable(root)
        {
            return None;
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(normal),
            ..
        } = self.probe_expression(third.value)?
        else {
            return None;
        };
        let exit = self.single_control_expression(*then_branch)?;
        let normal = self.probe_expression_statement(*normal)?;
        if !matches!(self.probe_expression(*condition)?, Expression::Name)
            || !self.builtin_expression(*condition, BuiltinType::Boolean)
            || !matches!(
                self.probe_expression(exit)?,
                Expression::Return { value: None, .. }
            )
            || !self.bare_int(normal)
            || !self.direct_singleton_prefix_body(outer, *condition, root, list_ty, *element)
        {
            return None;
        }
        Some(SingletonPrefix {
            factory,
            operand,
            receiver: receiver_id,
            root,
            control: third.value,
            exit,
        })
    }

    fn direct_singleton_prefix_body(
        &self,
        outer: UnitExpressionId,
        condition: ExpressionId,
        root: UnitSymbolId,
        list: UnitTypeId,
        element: UnitTypeId,
    ) -> bool {
        let check = || {
            let ast = self.parsed.ast();
            let &item = self
                .direct_return_borrow_callers
                .get_or_init(|| self.index_direct_return_callers())
                .get(&outer)?;
            let Item::Function {
                extension_receiver: None,
                parameters,
                type_parameters,
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        type_ref,
                        result_source: None,
                        ..
                    },
                ..
            } = ast.items().get(item).ok()?.payload()
            else {
                return None;
            };
            let [parameter] = parameters.as_slice() else {
                return None;
            };
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
                return None;
            };
            let [local, _, tail] = elements.as_slice() else {
                return None;
            };
            if !type_parameters.is_empty()
                || parameter.mode_marker.is_some()
                || self.marker_symbol(parameter.name).copied()
                    != self.reference_symbol(ast.expressions().get(condition).ok()?.span())
                || self
                    .typed
                    .type_ref_type(UnitTypeRefId::new(self.source_unit, *type_ref))
                    .and_then(|id| self.typed.types().get(id))
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            {
                return None;
            }
            let Statement::LocalVariable { declaration } =
                ast.statements().get(*local).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            if self.marker_symbol(*name).copied() != Some(root)
                || self
                    .indexed_list_forms()?
                    .get(&self.unit_expression(*initializer))
                    .copied()
                    .flatten()
                    != Some((list, element))
            {
                return None;
            }
            let initializers = self.plain_call_arguments(*initializer)?;
            if initializers.is_empty() || !initializers.iter().all(|arg| self.bare_int(arg.value)) {
                return None;
            }
            let tail = self.probe_expression_statement(*tail)?;
            let [arg] = self.plain_call_arguments(tail)? else {
                return None;
            };
            let consumed = self.place(arg.value).ok()??;
            let call = self.typed.call(self.unit_expression(tail))?;
            (matches!(self.probe_expression(arg.value), Some(Expression::Name))
                && consumed.is_root() && consumed.root() == root
                && matches!(call.target(), UnitCallTarget::Declaration(_))
                && call.receiver().is_none() && !call.aborts()
                && call.result_source() == CallableResultSource::Owned
                && self.builtin_expression(tail, BuiltinType::Unit)
                && matches!(call.arguments(), [row] if row.argument_index()==0 && row.parameter_index()==0
                            && row.parameter_type()==list && row.mode()==ParameterMode::Value && !row.crosses_thread()))
                .then_some(())
        };
        check().is_some()
    }
}
