//! Candidate control-shape index for conditional resource cleanup.
mod companion;
use super::*;
use crate::ownership_checking::compilation_unit::prepared_partial_resource::{
    ordinary_move_only_result_error, valid_result_receiver_error,
};
use crate::{
    parser::{LiteralKind, ValueParameter, VariableKind},
    type_checking::{
        CallableResultSource, Copyability, ExpressionCategory, NominalKind, UnitCallReceiverOrigin,
        UnitTypeKind,
    },
};

// Recognize once, lazily after the first potentially partial resource split.
// Dynamic checks, not this index, authenticate roots, effects and completion.
pub(super) fn sites(checker: &Checker<'_>) -> BTreeMap<UnitExpressionId, Site> {
    let ast = checker.parsed.ast();
    let expression = |id| {
        let Statement::Expression { expression } = ast.statements().get(id).ok()?.payload() else {
            return None;
        };
        Some(*expression)
    };
    checker
        .parsed
        .roots()
        .iter()
        .filter_map(|&item| {
            let Item::Function {
                form:
                    FunctionForm::Explicit {
                        body: FunctionBody::Block(body),
                        ..
                    },
                type_parameters,
                extension_receiver: None,
                parameters,
                ..
            } = ast.items().get(item).ok()?.payload()
            else {
                return None;
            };
            if !type_parameters.is_empty() || !matches!(parameters.len(), 1..=3) {
                return None;
            }
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
                return None;
            };
            if let Some((control, site)) = result_site(checker, item, parameters, elements, false)
                .or_else(|| result_site(checker, item, parameters, elements, true))
            {
                return Some((control, site));
            }
            let sequence = match elements.as_slice() {
                [_, _, _, first, second, _, _] if parameters.len() == 2 => Some([
                    checker.unit_expression(expression(*first)?),
                    checker.unit_expression(expression(*second)?),
                ]),
                _ => None,
            };
            let (first, second, split, returned, early) = match elements.as_slice() {
                [first, _, last, _, split, _, returned] if sequence.is_some() => {
                    (*first, *last, *split, *returned, None)
                }
                [first, second, split, _, returned] if parameters.len() <= 2 => {
                    (*first, *second, *split, *returned, None)
                }
                [first, _, last, split, _, returned] if parameters.len() == 1 => {
                    (*first, *last, *split, *returned, None)
                }
                [first, second, split, dispatch, output, returned] if parameters.len() >= 2 => (
                    *first,
                    *second,
                    *split,
                    *returned,
                    Some((*dispatch, *output)),
                ),
                _ => return None,
            };
            // A one-formal six-statement body is the separate two-column
            // slice: three lexical owners, two Own calls, one common exit.
            let (first, second, split, returned, early, middle) = match elements.as_slice() {
                [first, middle, last, _, split, _, returned] if sequence.is_some() => {
                    (*first, *last, *split, *returned, None, Some(*middle))
                }
                [first, middle, last, split, _, returned] if parameters.len() == 1 => {
                    (*first, *last, *split, *returned, None, Some(*middle))
                }
                _ => (first, second, split, returned, early, None),
            };
            for statement in [Some(first), middle, Some(second)].into_iter().flatten() {
                let Statement::LocalVariable { declaration } =
                    ast.statements().get(statement).ok()?.payload()
                else {
                    return None;
                };
                let Item::Variable { initializer, .. } =
                    ast.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                let descriptor = checker
                    .typed
                    .construction(checker.unit_expression(*initializer))?;
                if checker.typed.is_resource_type(descriptor.result_type()) != Some(true) {
                    return None;
                }
            }
            let control = expression(split)?;
            let returned = checker.unit_expression(expression(returned)?);
            let Expression::If { condition, .. } = ast.expressions().get(control).ok()?.payload()
            else {
                return None;
            };
            if checker
                .typed
                .expression_type(checker.unit_expression(*condition))
                != checker.typed.types().builtin(BuiltinType::Boolean)
                || !matches!(
                    ast.expressions().get(*condition).ok()?.payload(),
                    Expression::Name
                )
            {
                return None;
            }
            let control = checker.unit_expression(control);
            let early = if let Some((dispatch, output)) = early {
                Some(early_exit(checker, control, dispatch, output, returned)?)
            } else {
                sole_common_exit(checker, control, returned)?;
                None
            };
            if let Some([first, second]) = sequence {
                let selector = |control: UnitExpressionId| {
                    let Expression::If {
                        condition,
                        else_branch: Some(_),
                        ..
                    } = ast.expressions().get(control.expression()).ok()?.payload()
                    else {
                        return None;
                    };
                    let expression = checker.unit_expression(*condition);
                    let place = checker.place(*condition).ok()??;
                    (place.is_root()
                        && checker.symbol_kind(place.root())
                            == Some(crate::name_resolution::SymbolKind::ValueParameter)
                        && checker.typed.expression_type(expression)
                            == checker.typed.types().builtin(BuiltinType::Boolean)
                        && matches!(
                            ast.expressions().get(*condition).ok()?.payload(),
                            Expression::Name
                        ))
                    .then_some(place.root())
                };
                if selector(first)? == selector(second)? {
                    return None;
                }
            }
            Some((
                control,
                Site {
                    callable: UnitItemId::new(checker.source_unit, item),
                    returned,
                    parameter_count: parameters.len(),
                    early,
                    multiple: middle.is_some(),
                    sequential: sequence,
                    result: None,
                },
            ))
        })
        .flat_map(|(control, site)| {
            std::iter::once((control, site)).chain(site.sequential.map(|[first, _]| (first, site)))
        })
        .collect()
}

// Admit only the existing whole-carrier Result handoff, not an arbitrary
// expression with a resource type. The dynamic split checks the actual roots.
fn result_root(
    checker: &Checker<'_>,
    locals: &[StatementId],
    parameters: &[ValueParameter],
) -> Option<ResultRootSite> {
    let (carrier, owner) = match locals {
        [carrier, owner] => (Some(*carrier), *owner),
        [owner] => (None, *owner),
        _ => return None,
    };
    let ast = checker.parsed.ast();
    let typed = checker.typed;
    let immutable_local = |statement| {
        let Statement::LocalVariable { declaration } =
            ast.statements().get(statement).ok()?.payload()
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
        Some((
            *checker.marker_symbol(*name)?,
            checker.unit_expression(*initializer),
        ))
    };
    let (root, acquisition) = immutable_local(owner)?;
    let descriptor = typed.result_propagation(acquisition)?;
    let operand = descriptor.operand();
    let carrier_type = descriptor.operand_carrier();
    if operand.source_unit() != checker.source_unit {
        return None;
    }
    let (carrier, factory) = match carrier {
        Some(carrier) => {
            let (carrier, factory) = immutable_local(carrier)?;
            if root == carrier
                || typed.symbol_type(carrier) != Some(carrier_type)
                || !matches!(
                    ast.expressions().get(operand.expression()).ok()?.payload(),
                    Expression::Name
                )
                || !checker
                    .place(operand.expression())
                    .ok()
                    .flatten()
                    .is_some_and(|place| place.is_root() && place.root() == carrier)
            {
                return None;
            }
            (ResultRootCarrier::Named(carrier), factory)
        }
        None => {
            if typed.expression_category(operand) != Some(ExpressionCategory::Temporary)
                || typed.expression_type(operand) != Some(carrier_type)
            {
                return None;
            }
            (ResultRootCarrier::DirectTemporary, operand)
        }
    };
    let call = typed.call(factory)?;
    let [parameter] = call.arguments() else {
        return None;
    };
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = ast.expressions().get(factory.expression()).ok()?.payload()
    else {
        return None;
    };
    let argument = arguments.get(parameter.argument_index())?;
    if arguments.len() != 1
        || parameter.parameter_index() != 0
        || argument.named_prefix.is_some()
        || argument.mode_marker.is_some()
    {
        return None;
    }
    let argument = checker.unit_expression(argument.value);
    let bool_type = typed.types().builtin(BuiltinType::Boolean)?;
    let argument_is_exact = match ast.expressions().get(argument.expression()).ok()?.payload() {
        Expression::Literal(LiteralKind::Boolean(_)) => {
            parameters.len() <= 2 && parameter.category() == ExpressionCategory::Temporary
        }
        Expression::Name if parameters.len() == 3 => checker
            .place(argument.expression())
            .ok()
            .flatten()
            .is_some_and(|place| {
                place.is_root()
                    && typed.symbol_type(place.root()) == Some(bool_type)
                    && parameters.iter().any(|formal| {
                        formal.mode_marker.is_none()
                            && checker.marker_symbol(formal.name) == Some(&place.root())
                    })
            }),
        _ => false,
    };
    let success = descriptor.success_type();
    let Some(UnitTypeKind::Nominal {
        declaration,
        arguments,
    }) = typed.types().get(success)
    else {
        return None;
    };
    let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
    let companion = match call.target() {
        UnitCallTarget::Declaration(_)
            if nominal.kind() == NominalKind::Class
                && matches!(carrier, ResultRootCarrier::Named(_)) =>
        {
            if parameter.parameter_type() != bool_type || !argument_is_exact {
                return None;
            }
            false
        }
        UnitCallTarget::Symbol(_) if nominal.kind() == NominalKind::ValueClass => {
            if !type_arguments.is_empty()
                || !ordinary_move_only_result_error(typed, descriptor.error_type())
            {
                return None;
            }
            companion::accepts(
                checker, nominal, *callee, call, *parameter, argument, parameters,
            )?;
            true
        }
        _ => return None,
    };
    if typed.copyability(carrier_type) != Copyability::MoveOnly
        || typed.symbol_type(root) != Some(success)
        || typed.expression_type(acquisition) != Some(success)
        || typed.expression_falls_through(acquisition) != Some(true)
        || !arguments.is_empty()
        || typed.is_resource_type(success) != Some(true)
        || call.expression() != factory
        || call.receiver().is_some()
        || call.aborts()
        || call.result_source() != CallableResultSource::Owned
        || call.return_type() != carrier_type
        // The unmarked scalar formal uses Borrow in the typed call contract.
        || parameter.mode() != ParameterMode::Borrow
        || parameter.crosses_thread()
    {
        return None;
    }
    Some(ResultRootSite {
        companion,
        carrier,
        root,
        factory,
        argument,
        acquisition,
        return_carrier: descriptor.return_carrier(),
    })
}

// An ordinary immutable local consumes the Result carrier, not its named Borrow receiver.
fn member_observation(
    checker: &Checker<'_>,
    statement: StatementId,
    root: ResultRootSite,
    close: crate::type_checking::UnitResultPropagationDescriptor,
) -> Option<MemberObservationSite> {
    let ast = checker.parsed.ast();
    let Statement::LocalVariable { declaration } = ast.statements().get(statement).ok()?.payload()
    else {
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
    let propagation = checker.unit_expression(*initializer);
    let row = checker.typed.result_propagation(propagation)?;
    let call = row.operand();
    let owner = checker.typed.symbol_type(root.root)?;
    let desc = checker.typed.call(call)?;
    let receiver = desc.receiver()?;
    let UnitCallReceiverOrigin::Expression(operand) = receiver.origin() else {
        return None;
    };
    let node = ast.expressions().get(operand.expression()).ok()?;
    let place = checker.place(operand.expression()).ok()??;
    (call.source_unit() == checker.source_unit
        && operand.source_unit() == checker.source_unit
        && matches!(node.payload(), Expression::Name)
        && place.is_root()
        && place.root() == root.root
        && desc.expression() == call
        && matches!(desc.target(), UnitCallTarget::Symbol(_))
        && desc.instance().type_arguments().is_empty()
        && desc.arguments().is_empty()
        && desc.result_source() == CallableResultSource::Owned
        && !desc.aborts()
        && !receiver.is_qualified_super()
        && receiver.mode() == ParameterMode::Borrow
        && receiver.ty() == owner
        && checker.typed.expression_type(operand) == Some(owner)
        && checker.typed.expression_falls_through(propagation) == Some(true)
        && desc.return_type() == row.operand_carrier()
        && row.return_carrier() == close.return_carrier()
        && row.error_type() == close.error_type()
        && row.error_case() == close.error_case()
        && row.error_field() == close.error_field()
        && checker.typed.copyability(row.success_type()) == Copyability::Copyable
        && checker.typed.is_resource_type(row.success_type()) == Some(false))
    .then_some(MemberObservationSite { call, propagation })
}

// Source shape for the first exact single-owner Result contract. The planner
// still independently proves actual movement, continuing states, and cleanup.
fn result_site(
    checker: &Checker<'_>,
    item: crate::ast::ItemId,
    parameters: &[ValueParameter],
    elements: &[StatementId],
    ordinary: bool,
) -> Option<(UnitExpressionId, Site)> {
    let [before_return @ .., returned] = elements else {
        return None;
    };
    let returned = *returned;
    let (locals, split) = if ordinary {
        continuation::split_site(checker, before_return)?
    } else {
        let [locals @ .., split] = before_return else {
            return None;
        };
        if !matches!(locals.len(), 1..=3) {
            return None;
        }
        (locals, *split)
    };
    let parameter_count = parameters.len();
    if !(1..=3).contains(&parameter_count) {
        return None;
    }
    let ast = checker.parsed.ast();
    let expression = |statement| match ast.statements().get(statement).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let typed = checker.typed;
    let (locals, observation) = match locals {
        [prefix @ .., observed]
            if matches!(prefix.len(), 1 | 2) && expression(*observed).is_some() =>
        {
            let call = expression(*observed)?;
            if !matches!(
                ast.expressions().get(call).ok()?.payload(),
                Expression::Call { .. }
            ) {
                return None;
            }
            (prefix, Some(checker.unit_expression(call)))
        }
        locals => (locals, None),
    };
    let mut derived = result_root(checker, locals, parameters);
    let mut member_statement = None;
    let mut locals = locals;
    if derived.is_none()
        && observation.is_none()
        && let [prefix @ .., statement] = locals
        && let Some(root) = result_root(checker, prefix, parameters).filter(|root| root.companion)
    {
        locals = prefix;
        derived = Some(root);
        member_statement = Some(*statement);
    }
    if locals.len() > 2 || ordinary && !derived.is_some_and(|root| root.companion) {
        return None;
    }
    if (parameter_count == 3 || (observation.is_some() && locals.len() == 2)) && derived.is_none() {
        return None;
    }
    if derived.is_none() {
        for &local in locals {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(local).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable { initializer, .. } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let construction = typed.construction(checker.unit_expression(*initializer))?;
            if typed.is_resource_type(construction.result_type()) != Some(true) {
                return None;
            }
        }
    }
    let control = expression(split)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch,
        ..
    } = ast.expressions().get(control).ok()?.payload()
    else {
        return None;
    };
    if !matches!(
        ast.expressions().get(*condition).ok()?.payload(),
        Expression::Name
    ) || typed.expression_type(checker.unit_expression(*condition))
        != typed.types().builtin(BuiltinType::Boolean)
    {
        return None;
    }
    let arm_result = |arm| {
        if ordinary {
            continuation::first_arm_expression(checker, arm)
        } else {
            arm_expression(checker, arm)
        }
    };
    let retained = |arm, first: UnitExpressionId| {
        if ordinary {
            continuation::ordinary_arm(checker, arm)
        } else {
            static_output(checker, first.expression()).is_some()
        }
    };
    let then = arm_result(*then_branch)?;
    let (propagation, descriptor) = match else_branch {
        Some(otherwise) => {
            let other = arm_result(*otherwise)?;
            match (
                typed.result_propagation(then),
                typed.result_propagation(other),
            ) {
                (Some(row), None) if retained(*otherwise, other) => (then, row),
                (None, Some(row)) if retained(*then_branch, then) => (other, row),
                _ => return None,
            }
        }
        None if observation.is_none() && derived.is_some_and(|root| root.companion) => {
            (then, typed.result_propagation(then)?)
        }
        None => return None,
    };
    let member_observation = match member_statement {
        Some(statement) => Some(member_observation(
            checker, statement, derived?, descriptor,
        )?),
        None => None,
    };
    let error = descriptor.error_type();
    let one_owner_with_ordinary_error = observation.is_none()
        && (locals.len() == 1 && derived.is_none() || derived.is_some_and(|root| root.companion))
        && ordinary_move_only_result_error(typed, error);
    if descriptor.operand_carrier() != descriptor.return_carrier()
        || Some(descriptor.success_type()) != typed.types().builtin(BuiltinType::Unit)
        || !(valid_result_receiver_error(typed, error) || one_owner_with_ordinary_error)
        || (observation.is_some()
            && Some(descriptor.error_type()) == typed.types().builtin(BuiltinType::Int))
        || typed.expression_falls_through(propagation) != Some(true)
    {
        return None;
    }
    if derived.is_some_and(|root| root.return_carrier != descriptor.return_carrier()) {
        return None;
    }
    let exit = expression(returned)?;
    let Expression::Return {
        value: Some(value), ..
    } = ast.expressions().get(exit).ok()?.payload()
    else {
        return None;
    };
    let construction = typed.construction(checker.unit_expression(*value))?;
    let [operand] = construction.arguments() else {
        return None;
    };
    if construction.result_type() != descriptor.return_carrier()
        || operand.parameter_symbol() != Some(descriptor.success_field())
    {
        return None;
    }
    let call = operand.argument().expression();
    let output = if ordinary {
        if !continuation::ordinary_expr(checker, *value)
            || !continuation::matches_transfer(
                checker,
                if then == propagation {
                    *then_branch
                } else {
                    (*else_branch)?
                },
                propagation,
                true,
            )
        {
            return None;
        }
        None
    } else {
        Some((returned, call, static_output(checker, call)?))
    };
    let control = checker.unit_expression(control);
    Some((
        control,
        Site {
            callable: UnitItemId::new(checker.source_unit, item),
            returned: checker.unit_expression(exit),
            parameter_count,
            early: None,
            multiple: false,
            sequential: None,
            result: Some(ResultSite {
                propagation,
                derived,
                call: descriptor.operand(),
                output,
                observation,
                member_observation,
            }),
        },
    ))
}
