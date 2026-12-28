//! Preserve the actual owned temporary returned by one direct local factory
//! during immediate invocation. No callable origin or layout is synthesized.
use super::*;
use crate::{
    ownership_checking::{UnitValueDeliveryKind, UnitValueDeliverySource},
    parser::{IntegerLiteralKind, LiteralKind, VariableKind},
    source::Span,
    type_checking::{BuiltinType, CallableResultSource, UnitCallTarget, UnitConstructionTarget},
};

pub(super) struct Deliveries {
    by_call: BTreeMap<(UnitExpressionId, UnitExpressionId), Option<usize>>,
    full_initializers: BTreeSet<UnitExpressionId>,
}

impl DropPlanner<'_, '_> {
    pub(super) fn explicit_function_callee(
        &self,
        outer: ExpressionId,
        mut callee: ExpressionId,
    ) -> Result<Option<(ExpressionId, Span)>, OwnershipCheckingError> {
        let authored = callee;
        loop {
            let node = self.checker.parsed.ast().expressions().get(callee)?;
            match node.payload() {
                Expression::Group { expression } => callee = *expression,
                Expression::CallableReference { receiver: None, .. } => {
                    return Ok(self
                        .checker
                        .named_callable(callee)
                        .map(|_| (callee, node.span())));
                }
                Expression::Call { .. } if callee == authored => {
                    return Ok(self
                        .direct_owned_factory_callee(outer, callee)
                        .map(|()| (callee, node.span())));
                }
                _ => return Ok(None),
            }
        }
    }

    /// The exact direct factory returns an owned move closure over its
    /// single nominal formal. The outer call reads that temporary before
    /// evaluating its sole Borrow Int operand. Existing pending-owner
    /// traversal subsequently records actual retirement on both normal and
    /// genuinely interrupted argument paths.
    fn direct_owned_factory_callee(
        &self,
        outer: ExpressionId,
        factory: ExpressionId,
    ) -> Option<()> {
        let checker = self.checker;
        let typed = checker.typed;
        let ast = checker.parsed.ast();
        let outer_id = checker.unit_expression(outer);
        let factory_id = checker.unit_expression(factory);
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(outer).ok()?.payload()
        else {
            return None;
        };
        let [operand] = arguments.as_slice() else {
            return None;
        };
        let operand_id = checker.unit_expression(operand.value);
        let outer_call = typed.call(outer_id)?;
        let [mapped] = outer_call.arguments() else {
            return None;
        };
        let int = typed.types().builtin(BuiltinType::Int)?;
        if *callee != factory
            || !type_arguments.is_empty()
            || operand.mode_marker.is_some()
            || operand.named_prefix.is_some()
            || outer_call.target() != UnitCallTarget::FunctionValue
            || outer_call.receiver().is_some()
            || outer_call.aborts()
            || outer_call.result_source() != CallableResultSource::Owned
            || outer_call.return_type() != int
            || mapped.mode() != ParameterMode::Borrow
            || mapped.argument_index() != 0
            || mapped.parameter_index() != 0
            || mapped.parameter_type() != int
            || mapped.category() != ExpressionCategory::Temporary
            || mapped.crosses_thread()
            || !self.direct_factory_argument(operand.value, int)
            || typed.expression_type(operand_id) != Some(int)
            || !checker.entered_calls.contains(&outer_id)
            || checker.call_dispatch.get(&outer_id) != Some(&true)
            || !checker.completed_arguments.contains(&operand_id)
        {
            return None;
        }

        let factory_call = typed.call(factory_id)?;
        let UnitCallTarget::Declaration(target) = factory_call.target() else {
            return None;
        };
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(factory).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let argument_id = checker.unit_expression(argument.value);
        let [mapping] = factory_call.arguments() else {
            return None;
        };
        if factory_call.receiver().is_some()
            || factory_call.aborts()
            || factory_call.result_source() != CallableResultSource::Owned
            || !factory_call.instance().type_arguments().is_empty()
            || !type_arguments.is_empty()
            || mapping.mode() != ParameterMode::Value
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.category() != ExpressionCategory::Temporary
            || mapping.crosses_thread()
            || argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
            || typed.expression_type(factory_id) != Some(factory_call.return_type())
            || typed.expression_category(factory_id) != Some(ExpressionCategory::Temporary)
            || typed.expression_falls_through(factory_id) != Some(true)
            || !checker.entered_calls.contains(&factory_id)
            || checker.call_dispatch.get(&factory_id) != Some(&true)
            || !checker.completed_arguments.contains(&argument_id)
        {
            return None;
        }
        let UnitTypeKind::Function {
            parameters,
            return_type,
            ..
        } = typed.types().get(factory_call.return_type())?
        else {
            return None;
        };
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        if parameter.mode() != ParameterMode::Borrow || parameter.ty() != int || *return_type != int
        {
            return None;
        }
        let declaration = checker.names.index().declarations().get(target.index())?;
        if declaration.id() != target || declaration.source_unit() != checker.source_unit {
            return None;
        }
        let callable = typed.signatures().declaration(target)?.callable()?;
        let [formal] = callable.parameters() else {
            return None;
        };
        if callable.receiver().is_some()
            || !callable.type_parameters().is_empty()
            || callable.return_type() != factory_call.return_type()
            || formal.mode() != ParameterMode::Value
            || formal.ty() != mapping.parameter_type()
        {
            return None;
        }
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body:
                        FunctionBody::Expression {
                            expression: lambda, ..
                        },
                    ..
                },
            ..
        } = ast.items().get(declaration.root()).ok()?.payload()
        else {
            return None;
        };
        if !matches!(
            ast.expressions().get(*lambda).ok()?.payload(),
            Expression::Lambda { .. }
        ) || typed.expression_type(checker.unit_expression(*lambda))
            != Some(factory_call.return_type())
        {
            return None;
        }
        let mut captures = checker.captures_of(*lambda);
        let capture = captures.next()?;
        if captures.next().is_some()
            || capture.mode() != ClosureCaptureMode::Owned
            || capture.effect() != ClosureCaptureEffect::Move
            || capture.source() != UnitClosureCaptureSource::Symbol(formal.symbol()?)
            || capture.ty() != formal.ty()
        {
            return None;
        }
        let constructor = typed.construction(argument_id)?;
        if !matches!(constructor.target(), UnitConstructionTarget::Nominal(_))
            || constructor.result_type() != formal.ty()
            || typed.expression_type(argument_id) != Some(formal.ty())
            || !self.is_move_only_temporary(argument.value)
            || typed.expression_falls_through(argument_id) != Some(true)
        {
            return None;
        }

        // Drop planning sees the finalized per-source delivery suffix. Build
        // the exact unique index once and share it with nested planners.
        let rows = &checker.value_deliveries[checker.source_delivery_base..];
        let index = self.factory_callee_deliveries.get_or_init(|| {
            let mut by_call = BTreeMap::new();
            for (ordinal, row) in rows.iter().enumerate() {
                by_call
                    .entry((row.call(), row.argument()))
                    .and_modify(|prior| *prior = None)
                    .or_insert(Some(ordinal));
            }
            // Do not shorten a temporary's lifetime inside a containing
            // expression. Only a standalone local val initializer is covered.
            let full_initializers = ast
                .statements()
                .iter()
                .filter_map(|(_, statement)| {
                    let Statement::LocalVariable { declaration } = statement.payload() else {
                        return None;
                    };
                    let Item::Variable {
                        kind: VariableKind::Val,
                        initializer,
                        ..
                    } = ast.items().get(*declaration).ok()?.payload()
                    else {
                        return None;
                    };
                    Some(checker.unit_expression(*initializer))
                })
                .collect();
            Deliveries {
                by_call,
                full_initializers,
            }
        });
        let delivery = rows.get(
            index
                .by_call
                .get(&(factory_id, argument_id))
                .copied()
                .flatten()?,
        )?;
        (index.full_initializers.contains(&outer_id)
            && delivery.kind() == UnitValueDeliveryKind::Temporary
            && delivery.source() == &UnitValueDeliverySource::Temporary(argument_id)
            && delivery.parameter_span() == Some(formal.span())
            && delivery.span() == ast.expressions().get(argument.value).ok()?.span())
        .then_some(())
    }

    // The admitted original has one literal operand; its bounded adjacent
    // case returns from one arm before the invocation and uses a literal on
    // the other. Ordinary pending cleanup, not this syntax check, records
    // the actual abandoned owner on that return edge.
    fn direct_factory_argument(
        &self,
        expression: ExpressionId,
        int: crate::type_checking::UnitTypeId,
    ) -> bool {
        let checked = || -> Option<()> {
            let checker = self.checker;
            let typed = checker.typed;
            let ast = checker.parsed.ast();
            let literal = |id: ExpressionId| {
                matches!(
                    ast.expressions().get(id).ok().map(|row| row.payload()),
                    Some(Expression::Literal(LiteralKind::Integer(
                        IntegerLiteralKind::Unsuffixed
                    )))
                ) && typed.expression_type(checker.unit_expression(id)) == Some(int)
                    && typed.expression_falls_through(checker.unit_expression(id)) == Some(true)
            };
            if literal(expression) {
                return Some(());
            }
            let Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            } = ast.expressions().get(expression).ok()?.payload()
            else {
                return None;
            };
            let condition_node = ast.expressions().get(*condition).ok()?;
            if !matches!(condition_node.payload(), Expression::Name) {
                return None;
            }
            let flag = checker.reference_symbol(condition_node.span())?;
            if flag.source_unit() != checker.source_unit
                || checker
                    .names
                    .source_units()
                    .get(flag.source_unit().index())?
                    .resolution()
                    .symbols()
                    .get(flag.symbol().index())?
                    .kind()
                    != crate::name_resolution::SymbolKind::ValueParameter
                || checker.bindings.get(&flag)?.kind()
                    != crate::ownership_checking::OwnershipBindingKind::Shared
                || typed.symbol_type(flag) != typed.types().builtin(BuiltinType::Boolean)
            {
                return None;
            }
            let single = |statement| {
                let (Statement::Block { elements } | Statement::ControlBody { elements }) =
                    ast.statements().get(statement).ok()?.payload()
                else {
                    return None;
                };
                let [only] = elements.as_slice() else {
                    return None;
                };
                let Statement::Expression { expression } =
                    ast.statements().get(*only).ok()?.payload()
                else {
                    return None;
                };
                Some(*expression)
            };
            let returned = single(*then_branch)?;
            let continuing = single(*other)?;
            (matches!(
                ast.expressions().get(returned).ok()?.payload(),
                Expression::Return { value: None, .. }
            ) && typed.expression_falls_through(checker.unit_expression(returned)) == Some(false)
                && literal(continuing))
            .then_some(())
        };
        checked().is_some()
    }
}
