//! Bounded typed candidate; actual planner retirement seals executable admission.
use super::*;
use crate::{
    ast::{ItemId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{
        CallArgument, Expression, FunctionBody, FunctionForm, IntegerLiteralKind, Item,
        LiteralKind, ParameterModeMarker, Statement, VariableKind,
    },
    type_checking::{BorrowReturnOrigin, BuiltinType, IntrinsicTypeConstructor, UnitTypeRefId},
};
use std::collections::BTreeMap;

pub(in crate::ownership_checking::compilation_unit::dataflow) mod pair;
mod singleton_prefix;

#[derive(Clone, Copy, PartialEq, Eq)]
enum LocalOwnerForm {
    LiteralOnly,
    LiteralOrFactory,
    FactoryOnly,
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn early_borrow_return_candidate(
        &self,
        outer: ExpressionId,
        argument: ExpressionId,
    ) -> Option<(ExpressionId, ExpressionId, Option<ExpressionId>)> {
        if let Some(site) = self.mixed_site(self.unit_expression(outer))
            && site.left == self.unit_expression(argument)
        {
            return Some((site.control.expression(), site.exit.expression(), None));
        }
        if let Some(site) = self
            .singleton_borrow_prefix(self.unit_expression(outer), self.unit_expression(argument))
        {
            return Some((site.control, site.exit, None));
        }
        if let Some(candidate) = self.imported_member_return_candidate(outer, argument) {
            return Some(candidate);
        }
        if let Some(pair) = self.list_return_pair(self.unit_expression(outer))
            && pair.operands.contains(&self.unit_expression(argument))
        {
            return Some((pair.control, pair.exit, None));
        }
        let [first, second] = self.plain_call_arguments(outer)? else {
            return None;
        };
        if first.value != argument {
            return None;
        }
        let outer_call = self.typed.call(self.unit_expression(outer))?;
        let [first_map, second_map] = outer_call.arguments() else {
            return None;
        };
        if !matches!(outer_call.target(), UnitCallTarget::Declaration(_))
            || outer_call.receiver().is_some()
            || outer_call.aborts()
            || outer_call.result_source() != CallableResultSource::Owned
            || !self.builtin_expression(outer, BuiltinType::Unit)
            || first_map.mode() != ParameterMode::Borrow
            || second_map.mode() == ParameterMode::Inout
            || first_map.argument_index() != 0
            || first_map.parameter_index() != 0
            || second_map.argument_index() != 1
            || second_map.parameter_index() != 1
            || first_map.crosses_thread()
            || second_map.crosses_thread()
            || self.typed.types().get(second_map.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        {
            return None;
        }
        let [source] = self.plain_call_arguments(argument)? else {
            return None;
        };
        let inner = self.typed.call(self.unit_expression(argument))?;
        let [source_map] = inner.arguments() else {
            return None;
        };
        let list = first_map.parameter_type();
        let Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::List,
            arguments,
        }) = self.typed.types().get(list)
        else {
            return None;
        };
        let [element] = arguments.as_slice() else {
            return None;
        };
        let string_factory = match self.typed.types().get(*element) {
            Some(UnitTypeKind::Builtin(BuiltinType::Int)) => false,
            Some(UnitTypeKind::Builtin(BuiltinType::String)) => true,
            _ => return None,
        };
        if !matches!(inner.target(), UnitCallTarget::Declaration(_))
            || inner.receiver().is_some()
            || inner.aborts()
            || inner.borrow_return()?.origin() != BorrowReturnOrigin::Parameter(0)
            || source_map.argument_index() != 0
            || source_map.parameter_index() != 0
            || source_map.mode() != ParameterMode::Borrow
            || source_map.crosses_thread()
            || source_map.parameter_type() != list
            || self.typed.expression_type(self.unit_expression(argument))? != list
            || self
                .typed
                .expression_type(self.unit_expression(source.value))?
                != list
            || !matches!(self.probe_expression(source.value)?, Expression::Name)
        {
            return None;
        }
        let place = self.place(source.value).ok()??;
        if !place.is_root()
            || !matches!(
                self.symbol_kind(place.root()),
                Some(SymbolKind::Variable | SymbolKind::ValueParameter)
            )
            || !self.is_move_only_variable(place.root())
        {
            return None;
        }
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(otherwise),
            ..
        } = self.probe_expression(second.value)?
        else {
            return None;
        };
        if !matches!(self.probe_expression(*condition)?, Expression::Name)
            || !self.builtin_expression(*condition, BuiltinType::Boolean)
        {
            return None;
        }
        let (returned, returns_int, normal_parameter) = self
            .return_and_integer(*then_branch, *otherwise)
            .or_else(|| self.return_and_integer(*otherwise, *then_branch))?;
        if string_factory && (returns_int || normal_parameter.is_some()) {
            return None;
        }
        let normal_tail = self.direct_return_borrow_caller(
            outer,
            *condition,
            place.root(),
            returns_int,
            normal_parameter,
            string_factory,
        )?;
        Some((second.value, returned, normal_tail))
    }

    /// Both alternatives have the same narrow syntax contract; preserve the
    /// actual return expression so the planner must prove its own CFG edge.
    fn return_and_integer(
        &self,
        returning: StatementId,
        continuing: StatementId,
    ) -> Option<(ExpressionId, bool, Option<UnitSymbolId>)> {
        let returned = self.single_control_expression(returning)?;
        let continued = self.probe_expression_statement(continuing)?;
        let Expression::Return { value, .. } = self.probe_expression(returned)? else {
            return None;
        };
        if value.is_some_and(|result| !self.bare_int(result)) {
            return None;
        }
        if self.bare_int(continued) {
            return Some((returned, value.is_some(), None));
        }
        // A dynamic normal operand may read only the caller's own Int
        // parameter. It cannot compute/call, or change the early return value.
        let node = self.parsed.ast().expressions().get(continued).ok()?;
        if value.is_some()
            || !matches!(node.payload(), Expression::Name)
            || !self.builtin_expression(continued, BuiltinType::Int)
        {
            return None;
        }
        let parameter = self.reference_symbol(node.span())?;
        (self.symbol_kind(parameter) == Some(SymbolKind::ValueParameter)).then_some((
            returned,
            false,
            Some(parameter),
        ))
    }

    fn bare_int(&self, expression: ExpressionId) -> bool {
        matches!(
            self.probe_expression(expression),
            Some(Expression::Literal(LiteralKind::Integer(
                IntegerLiteralKind::Unsuffixed
            )))
        ) && self.builtin_expression(expression, BuiltinType::Int)
    }

    fn statement_bare_int_return(&self, statement: StatementId) -> Option<ExpressionId> {
        let expression = self.probe_expression_statement(statement)?;
        matches!(self.probe_expression(expression)?,
            Expression::Return { value: Some(value), .. } if self.bare_int(*value))
        .then_some(expression)
    }

    fn direct_return_borrow_caller(
        &self,
        outer: ExpressionId,
        condition: ExpressionId,
        root: UnitSymbolId,
        returns_int: bool,
        normal_parameter: Option<UnitSymbolId>,
        string_factory: bool,
    ) -> Option<Option<ExpressionId>> {
        let ast = self.parsed.ast();
        let Some(condition) = ast
            .expressions()
            .get(condition)
            .ok()
            .and_then(|node| self.reference_symbol(node.span()))
        else {
            return None;
        };
        let Some(&item) = self
            .direct_return_borrow_callers
            .get_or_init(|| self.index_direct_return_callers())
            .get(&self.unit_expression(outer))
        else {
            return None;
        };
        let Ok(node) = ast.items().get(item) else {
            return None;
        };
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    type_ref,
                    result_source,
                    ..
                },
            ..
        } = node.payload()
        else {
            return None;
        };
        if !type_parameters.is_empty()
            || (string_factory
                && (result_source.is_some()
                    || self
                        .typed
                        .type_ref_type(UnitTypeRefId::new(self.source_unit, *type_ref))
                        .and_then(|id| self.typed.types().get(id))
                        != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))))
            || (returns_int
                && (result_source.is_some()
                    || self
                        .typed
                        .type_ref_type(UnitTypeRefId::new(self.source_unit, *type_ref))
                        .and_then(|id| self.typed.types().get(id))
                        != Some(&UnitTypeKind::Builtin(BuiltinType::Int))))
        {
            return None;
        }
        let Ok(body) = ast.statements().get(*body) else {
            return None;
        };
        let Statement::Block { elements } = body.payload() else {
            return None;
        };
        let (parameter, tail, normal_tail) = match (
            returns_int,
            normal_parameter,
            parameters.as_slice(),
            elements.as_slice(),
        ) {
            (true, None, [parameter], [local, _, tail, returned])
                if self.local_return_borrow_owner(*local, root, LocalOwnerForm::LiteralOnly) =>
            {
                (
                    parameter,
                    tail,
                    Some(self.statement_bare_int_return(*returned)?),
                )
            }
            (false, None, [parameter], [local, _, tail])
                if self.local_return_borrow_owner(
                    *local,
                    root,
                    if string_factory {
                        LocalOwnerForm::FactoryOnly
                    } else {
                        LocalOwnerForm::LiteralOrFactory
                    },
                ) =>
            {
                (parameter, tail, None)
            }
            (false, None, [first, second], [_, tail])
                if !string_factory
                    && self.symbol_kind(root) == Some(SymbolKind::ValueParameter) =>
            {
                // Find the exact owned entry binding, independent of declaration
                // order; the remaining parameter must still be the condition.
                let owns_root = |mode, name| {
                    matches!(mode, Some(ParameterModeMarker::Own(_)))
                        && self.marker_symbol(name).copied() == Some(root)
                };
                match (
                    owns_root(first.mode_marker, first.name),
                    owns_root(second.mode_marker, second.name),
                ) {
                    (true, false) => (second, tail, None),
                    (false, true) => (first, tail, None),
                    _ => return None,
                }
            }
            (false, Some(normal), [parameter, count], [local, _, tail])
                if count.mode_marker.is_none()
                    && result_source.is_none()
                    && self
                        .typed
                        .type_ref_type(UnitTypeRefId::new(self.source_unit, *type_ref))
                        .and_then(|id| self.typed.types().get(id))
                        == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                    && self.marker_symbol(count.name).copied() == Some(normal)
                    && self
                        .typed
                        .symbol_type(normal)
                        .and_then(|ty| self.typed.types().get(ty))
                        == Some(&UnitTypeKind::Builtin(BuiltinType::Int))
                    && self.local_return_borrow_owner(
                        *local,
                        root,
                        LocalOwnerForm::LiteralOnly,
                    ) =>
            {
                (parameter, tail, None)
            }
            _ => return None,
        };
        if parameter.mode_marker.is_some()
            || self.marker_symbol(parameter.name).copied() != Some(condition)
        {
            return None;
        }
        let Some(tail) = self.probe_expression_statement(*tail) else {
            return None;
        };
        let Some([arg]) = self.plain_call_arguments(tail) else {
            return None;
        };
        let Some(call) = self.typed.call(self.unit_expression(tail)) else {
            return None;
        };
        (matches!(call.target(), UnitCallTarget::Declaration(_))
            && !call.aborts()
            && call.receiver().is_none()
            && call.result_source() == CallableResultSource::Owned
            && self.builtin_expression(tail, BuiltinType::Unit)
            && matches!(call.arguments(), [mapping] if mapping.mode() == ParameterMode::Value
                    && mapping.argument_index() == 0 && mapping.parameter_index() == 0
                    && !mapping.crosses_thread())
            && matches!(self.probe_expression(arg.value), Some(Expression::Name))
            && self
                .place(arg.value)
                .ok()
                .flatten()
                .is_some_and(|place| place.is_root() && place.root() == root))
        .then_some(normal_tail)
    }

    fn local_return_borrow_owner(
        &self,
        local: StatementId,
        root: UnitSymbolId,
        form: LocalOwnerForm,
    ) -> bool {
        let ast = self.parsed.ast();
        let Ok(local) = ast.statements().get(local) else {
            return false;
        };
        let Statement::LocalVariable { declaration } = local.payload() else {
            return false;
        };
        let Ok(declaration) = ast.items().get(*declaration) else {
            return false;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name,
            initializer,
            ..
        } = declaration.payload()
        else {
            return false;
        };
        if self.marker_symbol(*name).copied() != Some(root) {
            return false;
        }
        if self
            .typed
            .container_construction(self.unit_expression(*initializer))
            .is_some()
        {
            return form != LocalOwnerForm::FactoryOnly
                && self.plain_call_arguments(*initializer).is_some_and(|args| {
                    !args.is_empty()
                        && args.iter().all(|arg| {
                            matches!(
                                self.probe_expression(arg.value),
                                Some(Expression::Literal(LiteralKind::Integer(
                                    IntegerLiteralKind::Unsuffixed
                                )))
                            )
                        })
                });
        }
        form != LocalOwnerForm::LiteralOnly
            && self
                .typed
                .symbol_type(root)
                .is_some_and(|list| self.typed_owned_list_factory(*initializer, list))
    }

    fn typed_owned_list_factory(&self, initializer: ExpressionId, list: UnitTypeId) -> bool {
        let Some([]) = self.plain_call_arguments(initializer) else {
            return false;
        };
        let id = self.unit_expression(initializer);
        let Some(call) = self.typed.call(id) else {
            return false;
        };
        let UnitCallTarget::Declaration(target) = call.target() else {
            return false;
        };
        let Some(declaration) = self.names.index().declarations().get(target.index()) else {
            return false;
        };
        let Some(signature) = self
            .typed
            .signatures()
            .declaration(target)
            .and_then(|decl| decl.callable())
        else {
            return false;
        };
        // Check the resolved ordinary declaration and its exact owned result.
        // The planner will still require the formed local and actual transports.
        declaration.id() == target
            && declaration.kind() == SymbolKind::Function
            && signature.type_parameters().is_empty()
            && signature.parameters().is_empty()
            && signature.receiver().is_none()
            && signature.has_body()
            && call.instance().type_arguments().is_empty()
            && call.arguments().is_empty()
            && call.receiver().is_none()
            && !call.aborts()
            && call.result_source() == CallableResultSource::Owned
            && call.return_type() == list
            && self.typed.expression_type(id) == Some(list)
            && self.typed.expression_falls_through(id) == Some(true)
    }

    /// Index only the direct call statement in either supported caller body.
    /// Other caller constraints are still checked against its exact AST and types.
    fn index_direct_return_callers(&self) -> BTreeMap<UnitExpressionId, ItemId> {
        let ast = self.parsed.ast();
        self.parsed
            .roots()
            .iter()
            .copied()
            .filter_map(|item| {
                #[cfg(test)]
                pair::work::visit(pair::work::Lane::SourceItem);
                let Item::Function {
                    extension_receiver: None,
                    parameters,
                    form:
                        FunctionForm::Explicit {
                            body: FunctionBody::Block(body),
                            ..
                        },
                    ..
                } = ast.items().get(item).ok()?.payload()
                else {
                    return None;
                };
                let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload()
                else {
                    return None;
                };
                let call = match (parameters.len(), elements.as_slice()) {
                    (3, [call, _, _])
                    | (_, [_, _, call, _, _] | [_, call, _, _] | [_, call, _] | [call, _]) => call,
                    _ => return None,
                };
                let call = self.probe_expression_statement(*call)?;
                matches!(self.probe_expression(call)?, Expression::Call { .. })
                    .then_some((self.unit_expression(call), item))
            })
            .collect()
    }

    fn plain_call_arguments(&self, id: ExpressionId) -> Option<&[CallArgument]> {
        let Expression::Call {
            callee,
            type_arguments,
            arguments,
            ..
        } = self.probe_expression(id)?
        else {
            return None;
        };
        (type_arguments.is_empty()
            && matches!(self.probe_expression(*callee)?, Expression::Name)
            && arguments
                .iter()
                .all(|arg| arg.named_prefix.is_none() && arg.mode_marker.is_none()))
        .then_some(arguments)
    }

    fn probe_expression(&self, id: ExpressionId) -> Option<&Expression> {
        Some(self.parsed.ast().expressions().get(id).ok()?.payload())
    }

    fn single_control_expression(&self, id: StatementId) -> Option<ExpressionId> {
        let Statement::ControlBody { elements } =
            self.parsed.ast().statements().get(id).ok()?.payload()
        else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        self.probe_expression_statement(*statement)
    }

    fn probe_expression_statement(&self, id: StatementId) -> Option<ExpressionId> {
        let Statement::Expression { expression } =
            self.parsed.ast().statements().get(id).ok()?.payload()
        else {
            return None;
        };
        Some(*expression)
    }

    fn builtin_expression(&self, id: ExpressionId, expected: BuiltinType) -> bool {
        self.typed
            .expression_type(self.unit_expression(id))
            .and_then(|ty| self.typed.types().get(ty))
            == Some(&UnitTypeKind::Builtin(expected))
    }
}
