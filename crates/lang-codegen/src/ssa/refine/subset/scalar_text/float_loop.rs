//! L01: one ordinary closed Float accumulator loop, with independent Int
//! control. This is only a final family trigger; all existing checked body,
//! signature, continuation, temporary and drop gates still apply.
use super::super::source_function_identity::source_function_item;
use super::{Checker, RefineBody};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{
        AssignmentOperator, BinaryOperator, Expression, FunctionBody, FunctionForm, Item,
        LiteralKind, NameMarker, ParameterModeMarker, Statement, VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ParameterMode, UnitCallableTarget,
        UnitTypeId,
    },
};

impl Checker<'_, '_> {
    pub(in crate::ssa::refine::subset) fn closed_float_scalar_loop(&self) -> bool {
        let accepted = self.closed_float_loop_proof().is_some();
        #[cfg(test)]
        super::super::super::route_gate_trace::l01_float_loop(self.inputs.span, accepted);
        accepted
    }

    fn closed_float_loop_proof(&self) -> Option<()> {
        let inputs = self.inputs;
        let (Some(item), RefineBody::Block(body), [limit, mode]) = (
            inputs.function_item,
            &inputs.body,
            inputs.parameters.as_slice(),
        ) else {
            return None;
        };
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let float = inputs.typed.types().builtin(BuiltinType::Float)?;
        let boolean = inputs.typed.types().builtin(BuiltinType::Boolean)?;
        if inputs.return_type != float
            || inputs.typed.copyability(int) != Copyability::Copyable
            || inputs.typed.copyability(float) != Copyability::Copyable
            || inputs.receiver.is_some()
            || inputs.function_owner.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || inputs
                .direct_capture_calls
                .is_some_and(|calls| !calls.is_empty())
            || inputs.modes.as_slice() != [ParameterMode::Borrow, ParameterMode::Borrow]
            || limit == mode
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return None;
        };
        if key.is_specialized() || key.deinit_owner().is_some() {
            return None;
        }
        let names = inputs.names.names();
        let record = names.index().declarations().get(declaration.index())?;
        let source = names.source_units().get(inputs.source_unit.index())?;
        let indexed = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        if record.id() != declaration
            || record.kind() != SymbolKind::Function
            || record.source_unit() != inputs.source_unit
            || source.source_unit() != inputs.source_unit
            || indexed.id() != inputs.source_unit
            || indexed.source_id() != inputs.parsed.source_id()
            || source_function_item(
                inputs.parsed,
                record.root(),
                record.name_span(),
                item,
                &inputs.body,
            )?
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body: FunctionBody::Block(actual),
                    ..
                },
            ..
        } = ast.items().get(item).ok()?.payload()
        else {
            return None;
        };
        let signature = inputs
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        if actual != body
            || !type_parameters.is_empty()
            || !signature.type_parameters().is_empty()
            || !signature.has_body()
            || signature.target() != key.target()
            || signature.name_span() != record.name_span()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || signature.return_type() != float
            || signature.result_source() != CallableResultSource::Owned
            || parameters.len() != 2
            || signature.parameters().len() != 2
        {
            return None;
        }
        for ((parameter, checked), symbol) in parameters
            .iter()
            .zip(signature.parameters())
            .zip([*limit, *mode])
        {
            let NameMarker::Present(marker) = parameter.name else {
                return None;
            };
            let local = source.resolution().symbols().get(symbol.symbol().index())?;
            if symbol.source_unit() != inputs.source_unit
                || local.id() != symbol.symbol()
                || local.kind() != SymbolKind::ValueParameter
                || local.span() != marker
                || local.is_synthetic()
                || !matches!(
                    parameter.mode_marker,
                    None | Some(ParameterModeMarker::Borrow(_))
                )
                || checked.symbol() != Some(symbol)
                || checked.mode() != ParameterMode::Borrow
                || checked.ty() != int
                || self.symbol_type(symbol) != Some(int)
            {
                return None;
            }
        }
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [counter_decl, total_decl, loop_statement, tail] = elements.as_slice() else {
            return None;
        };
        let (while_condition, loop_body) =
            match *ast.statements().get(*loop_statement).ok()?.payload() {
                Statement::While {
                    condition, body, ..
                } => (Some(condition), body),
                Statement::Loop { body, .. } => (None, body),
                _ => return None,
            };
        let Statement::Block { elements } = ast.statements().get(loop_body).ok()?.payload() else {
            return None;
        };
        let [increment, skip, accumulate, early, stop, rest @ ..] = elements.as_slice() else {
            return None;
        };
        let counter = self.float_loop_assignment(*increment, int)?;
        let total = self.float_loop_assignment(*accumulate, float)?;
        if counter == total
            || [*limit, *mode].contains(&counter)
            || [*limit, *mode].contains(&total)
            || !self.float_loop_local(*counter_decl, counter, int)
            || !self.float_loop_local(*total_decl, total, float)
        {
            return None;
        }
        let (condition, action) = self.float_loop_guard(*skip)?;
        if !self.float_loop_int_literal_test(condition, counter, int, boolean)
            || !matches!(
                ast.expressions().get(action).ok()?.payload(),
                Expression::Continue { .. }
            )
        {
            return None;
        }
        let (condition, action) = self.float_loop_guard(*early)?;
        let Expression::Return {
            value: Some(value), ..
        } = *ast.expressions().get(action).ok()?.payload()
        else {
            return None;
        };
        if !self.float_loop_int_literal_test(condition, *mode, int, boolean)
            || !self.float_loop_add(value, total, float)
        {
            return None;
        }
        let (condition, action) = self.float_loop_guard(*stop)?;
        if !self.float_loop_int_literal_test(condition, *mode, int, boolean)
            || !matches!(
                ast.expressions().get(action).ok()?.payload(),
                Expression::Break { .. }
            )
        {
            return None;
        }
        match (while_condition, rest) {
            (Some(condition), []) => {
                if !self.float_loop_bound(
                    condition,
                    BinaryOperator::Less,
                    counter,
                    *limit,
                    int,
                    boolean,
                ) {
                    return None;
                }
            }
            (None, [bound]) => {
                let (condition, action) = self.float_loop_guard(*bound)?;
                if !self.float_loop_bound(
                    condition,
                    BinaryOperator::GreaterEqual,
                    counter,
                    *limit,
                    int,
                    boolean,
                ) || !matches!(
                    ast.expressions().get(action).ok()?.payload(),
                    Expression::Break { .. }
                ) {
                    return None;
                }
            }
            _ => return None,
        }
        let Statement::Expression { expression } = *ast.statements().get(*tail).ok()?.payload()
        else {
            return None;
        };
        let Expression::Return {
            value: Some(value), ..
        } = *ast.expressions().get(expression).ok()?.payload()
        else {
            return None;
        };
        (self.float_loop_name(value, total, float) && self.linear_scalar_statement(*body))
            .then_some(())
    }

    fn float_loop_local(
        &self,
        statement: StatementId,
        symbol: UnitSymbolId,
        ty: UnitTypeId,
    ) -> bool {
        let inputs = self.inputs;
        let ast = inputs.parsed.ast();
        let Ok(node) = ast.statements().get(statement) else {
            return false;
        };
        let Statement::LocalVariable { declaration } = *node.payload() else {
            return false;
        };
        let Ok(node) = ast.items().get(declaration) else {
            return false;
        };
        let Item::Variable {
            kind: VariableKind::Var,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = *node.payload()
        else {
            return false;
        };
        let Some(local) = inputs
            .names
            .names()
            .source_units()
            .get(inputs.source_unit.index())
            .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
        else {
            return false;
        };
        symbol.source_unit() == inputs.source_unit
            && local.id() == symbol.symbol()
            && local.kind() == SymbolKind::Variable
            && local.span() == name
            && !local.is_synthetic()
            && self.symbol_type(symbol) == Some(ty)
            && self.float_loop_literal(initializer, ty)
    }

    fn float_loop_name(
        &self,
        expression: ExpressionId,
        symbol: UnitSymbolId,
        ty: UnitTypeId,
    ) -> bool {
        self.expression_type(expression) == Some(ty)
            && self.reference(expression) == Some(symbol)
            && self
                .inputs
                .typed
                .expression_falls_through(self.id(expression))
                == Some(true)
            && self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .is_ok_and(|node| {
                    node.span().source_id() == self.inputs.parsed.source_id()
                        && matches!(node.payload(), Expression::Name)
                })
    }

    fn float_loop_literal(&self, expression: ExpressionId, ty: UnitTypeId) -> bool {
        self.expression_type(expression) == Some(ty)
            && self
                .inputs
                .typed
                .expression_falls_through(self.id(expression))
                == Some(true)
            && self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .is_ok_and(|node| {
                    node.span().source_id() == self.inputs.parsed.source_id()
                        && matches!(
                            node.payload(),
                            Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Float(_))
                        )
                })
    }

    fn float_loop_binary(
        &self,
        expression: ExpressionId,
        operator: BinaryOperator,
        ty: UnitTypeId,
    ) -> Option<(ExpressionId, ExpressionId)> {
        let node = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .ok()?;
        let Expression::Binary {
            left,
            operator: actual,
            right,
            ..
        } = *node.payload()
        else {
            return None;
        };
        (actual == operator
            && node.span().source_id() == self.inputs.parsed.source_id()
            && self.expression_type(expression) == Some(ty)
            && self
                .inputs
                .typed
                .expression_falls_through(self.id(expression))
                == Some(true))
        .then_some((left, right))
    }

    fn float_loop_add(
        &self,
        expression: ExpressionId,
        symbol: UnitSymbolId,
        ty: UnitTypeId,
    ) -> bool {
        self.float_loop_binary(expression, BinaryOperator::Add, ty)
            .is_some_and(|(left, right)| {
                self.float_loop_name(left, symbol, ty) && self.float_loop_literal(right, ty)
            })
    }

    fn float_loop_assignment(
        &self,
        statement: StatementId,
        ty: UnitTypeId,
    ) -> Option<UnitSymbolId> {
        let ast = self.inputs.parsed.ast();
        let Statement::Expression { expression } = *ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::Assignment {
            target,
            operator: AssignmentOperator::Assign,
            value,
            ..
        } = *ast.expressions().get(expression).ok()?.payload()
        else {
            return None;
        };
        let symbol = self.reference(target)?;
        let fact = self.inputs.typed.assignment(self.id(expression))?;
        (fact.expression() == self.id(expression)
            && fact.target() == self.id(target)
            && fact.value() == self.id(value)
            && fact.operator() == AssignmentOperator::Assign
            && self.c(fact.target_type()) == ty
            && fact.falls_through()
            && self.float_loop_name(target, symbol, ty)
            && self.float_loop_add(value, symbol, ty))
        .then_some(symbol)
    }

    fn float_loop_guard(&self, statement: StatementId) -> Option<(ExpressionId, ExpressionId)> {
        let ast = self.inputs.parsed.ast();
        let Statement::Expression { expression } = *ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::If {
            condition,
            then_branch,
            else_branch: None,
            ..
        } = *ast.expressions().get(expression).ok()?.payload()
        else {
            return None;
        };
        let (Statement::Block { elements } | Statement::ControlBody { elements }) =
            ast.statements().get(then_branch).ok()?.payload()
        else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression: action } =
            *ast.statements().get(*only).ok()?.payload()
        else {
            return None;
        };
        Some((condition, action))
    }

    fn float_loop_int_literal_test(
        &self,
        condition: ExpressionId,
        symbol: UnitSymbolId,
        int: UnitTypeId,
        boolean: UnitTypeId,
    ) -> bool {
        self.float_loop_binary(condition, BinaryOperator::Equal, boolean)
            .is_some_and(|(left, right)| {
                self.float_loop_name(left, symbol, int) && self.float_loop_literal(right, int)
            })
    }

    fn float_loop_bound(
        &self,
        condition: ExpressionId,
        operator: BinaryOperator,
        counter: UnitSymbolId,
        limit: UnitSymbolId,
        int: UnitTypeId,
        boolean: UnitTypeId,
    ) -> bool {
        self.float_loop_binary(condition, operator, boolean)
            .is_some_and(|(left, right)| {
                self.float_loop_name(left, counter, int) && self.float_loop_name(right, limit, int)
            })
    }
}
