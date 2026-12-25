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
    let mut requests = BTreeMap::new();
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
            if let Some((control, site)) = result_site(
                checker,
                item,
                parameters,
                elements,
                (false, false),
                &mut requests,
            )
            .or_else(|| {
                result_site(
                    checker,
                    item,
                    parameters,
                    elements,
                    (true, false),
                    &mut requests,
                )
            }) {
                return Some((control, site));
            }
            if let Some(pair) =
                sequential_result(checker, item, parameters, elements, &mut requests)
            {
                return Some(pair);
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
                [first, _, _, last, split, _, returned] if parameters.len() == 1 => {
                    (*first, *last, *split, *returned, None)
                }
                [first, _, _, _, last, split, _, returned] if parameters.len() == 1 => {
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
            // One-formal six-to-eight-statement bodies are the separate two-column
            // slice: bounded lexical owners, two Own calls, one common exit.
            let (first, second, split, returned, early, middle) = match elements.as_slice() {
                [first, middle, last, _, split, _, returned] if sequence.is_some() => {
                    (*first, *last, *split, *returned, None, Some(*middle))
                }
                [first, middle, last, split, _, returned] if parameters.len() == 1 => {
                    (*first, *last, *split, *returned, None, Some(*middle))
                }
                _ => (first, second, split, returned, early, None),
            };
            let (middle, extra_middle, third_middle) = match elements.as_slice() {
                [_, middle, extra, _, _, _, _] if parameters.len() == 1 => {
                    (Some(*middle), Some(*extra), None)
                }
                [_, middle, extra, third, _, _, _, _] if parameters.len() == 1 => {
                    (Some(*middle), Some(*extra), Some(*third))
                }
                _ => (middle, None, None),
            };
            for statement in [
                Some(first),
                middle,
                extra_middle,
                third_middle,
                Some(second),
            ]
            .into_iter()
            .flatten()
            {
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
    (requests, observation_binding): (&mut BTreeMap<UnitExpressionId, bool>, Option<UnitSymbolId>),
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
                checker,
                nominal,
                *callee,
                call,
                *parameter,
                argument,
                (parameters, requests, observation_binding),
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
    acquire: bool,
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
        && if acquire {
            checker.typed.copyability(row.operand_carrier()) == Copyability::MoveOnly
                && checker.typed.is_resource_type(row.success_type()) == Some(true)
        } else {
            checker.typed.copyability(row.success_type()) == Copyability::Copyable
                && checker.typed.is_resource_type(row.success_type()) == Some(false)
        })
    .then_some(MemberObservationSite { call, propagation })
}

// Source shape for the first exact single-owner Result contract. The planner
// still independently proves actual movement, continuing states, and cleanup.
fn signed_boolean_name(
    checker: &Checker<'_>,
    condition: crate::ast::ExpressionId,
    allow_negated: bool,
) -> Option<(crate::ast::ExpressionId, bool)> {
    let ast = checker.parsed.ast().expressions();
    let (name, negated) = match ast.get(condition).ok()?.payload() {
        Expression::Name => (condition, false),
        Expression::Prefix {
            operator: crate::parser::PrefixOperator::Not,
            operand,
            ..
        } if allow_negated => (*operand, true),
        _ => return None,
    };
    let ty = checker.typed.types().builtin(BuiltinType::Boolean)?;
    (matches!(ast.get(name).ok()?.payload(), Expression::Name)
        && [condition, name]
            .into_iter()
            .all(|id| checker.typed.expression_type(checker.unit_expression(id)) == Some(ty)))
    .then_some((name, negated))
}

fn result_site(
    checker: &Checker<'_>,
    item: crate::ast::ItemId,
    parameters: &[ValueParameter],
    elements: &[StatementId],
    (ordinary, allow_negated): (bool, bool),
    requests: &mut BTreeMap<UnitExpressionId, bool>,
) -> Option<(UnitExpressionId, Site)> {
    let [before_return @ .., returned] = elements else {
        return None;
    };
    let returned = *returned;
    // This narrow suffix is checked independently of arbitrary ordinary
    // effects. Keep the actual statements and two propagation identities.
    let suffix = (!ordinary)
        .then(|| {
            let [.., binding, close] = before_return else {
                return None;
            };
            let ast = checker.parsed.ast();
            let Statement::LocalVariable { declaration } =
                ast.statements().get(*binding).ok()?.payload()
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
            let Statement::Expression { expression } = ast.statements().get(*close).ok()?.payload()
            else {
                return None;
            };
            let acquire = checker.unit_expression(*initializer);
            let close = checker.unit_expression(*expression);
            checker.typed.result_propagation(acquire)?;
            checker.typed.result_propagation(close)?;
            Some(observation::suffix_receipt::Site {
                binding: *binding,
                acquire,
                close,
            })
        })
        .flatten();
    let before_return = if suffix.is_some() {
        &before_return[..before_return.len() - 2]
    } else {
        before_return
    };
    let exact_peers = if !ordinary && suffix.is_none() {
        peer_exit::source_suffix(checker, before_return)
    } else {
        None
    };
    let (locals, split, late_peers, terminal_scalar) = if let Some((locals, split, sites)) =
        exact_peers
    {
        (locals, split, Some(sites), None)
    } else if ordinary {
        let (locals, split, terminal_scalar) = continuation::split_site(checker, before_return)?;
        (locals, split, None, terminal_scalar)
    } else {
        let [locals @ .., split] = before_return else {
            return None;
        };
        if !matches!(locals.len(), 1..=4) {
            return None;
        }
        (locals, *split, None, None)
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
    let suffix_compare = match before_return {
        [fixed @ .., join, statement]
            if ordinary
                && terminal_scalar.is_none()
                && *join == split
                && fixed == locals
                && locals.len() == 3 =>
        {
            continuation::comparison_output(checker, *statement)
        }
        _ => None,
    };
    let mut derived = result_root(checker, locals, parameters, (requests, None));
    let mut second = None;
    // A single conditional close of the second owner. Both acquisitions are
    // direct, and the optional interposed declaration must be the second
    // acquisition's exact request operand, not just one of the same type.
    let mut between = None;
    let mut third_statement = None;
    if derived.is_none()
        && (!ordinary || suffix_compare.is_some())
        && observation.is_none()
        && let Some((a, middle, b, acquired)) = match locals {
            [a, b] => Some((*a, None, *b, None)),
            [a, middle, b] => Some((*a, Some(*middle), *b, None)),
            [a, middle, b, acquired] => Some((*a, Some(*middle), *b, Some(*acquired))),
            _ => None,
        }
    {
        let shared = match middle {
            Some(stmt) => {
                let Statement::LocalVariable { declaration } =
                    ast.statements().get(stmt).ok()?.payload()
                else {
                    return None;
                };
                let Item::Variable {
                    kind: VariableKind::Val,
                    name,
                    ..
                } = ast.items().get(*declaration).ok()?.payload()
                else {
                    return None;
                };
                Some(*checker.marker_symbol(*name)?)
            }
            None => None,
        };
        if let (Some(first), Some(next)) = (
            result_root(checker, &[a], parameters, (requests, None)),
            result_root(checker, &[b], parameters, (requests, shared)),
        ) && first.companion
            && next.companion
            && first.root != next.root
            && first.factory != next.factory
            && first.acquisition != next.acquisition
            && first.return_carrier == next.return_carrier
        {
            if let Some(shared) = shared {
                let place = checker.place(next.argument.expression()).ok()??;
                if !place.is_root() || place.root() != shared {
                    return None;
                }
            }
            between = middle;
            third_statement = acquired;
            derived = Some(first);
            second = Some(next);
        }
    }
    let mut member_statement = between;
    let mut locals = locals;
    if derived.is_none()
        && observation.is_none()
        && let [prefix @ .., statement] = locals
        && let Some(root) =
            result_root(checker, prefix, parameters, (requests, None)).filter(|root| root.companion)
    {
        locals = prefix;
        derived = Some(root);
        member_statement = Some(*statement);
    }
    if (locals.len() > 2 && between.is_none())
        || ordinary && !derived.is_some_and(|root| root.companion)
    {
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
    signed_boolean_name(checker, *condition, allow_negated)?;
    if second.is_some() && else_branch.is_some() {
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
            checker, statement, derived?, descriptor, false,
        )?),
        None => None,
    };
    let third = if let Some(statement) = third_statement {
        let first = derived?;
        let second = second?;
        let member = self::member_observation(checker, statement, first, descriptor, true)?;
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
        let root = *checker.marker_symbol(*name)?;
        let propagation = checker.unit_expression(*initializer);
        if member.propagation != propagation
            || root == first.root
            || root == second.root
            || member_observation.is_none()
            || member.call == first.factory
            || member.call == second.factory
            || typed.symbol_type(root)
                != typed
                    .result_propagation(propagation)
                    .map(|row| row.success_type())
        {
            return None;
        }
        Some((root, member))
    } else {
        None
    };
    if late_peers.is_some() && (third.is_none() || else_branch.is_some()) {
        return None;
    }
    if suffix.is_some()
        && (second.is_none() || third.is_some() || between.is_none() || else_branch.is_some())
    {
        return None;
    }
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
    if terminal_scalar.is_some() {
        // Only a trusted static output may follow the unpaired literal val.
        let arg = output::typed_output_operand(checker, call)?;
        if !matches!(ast.expressions().get(arg).ok()?.payload(), Expression::String { parts, .. }
            if parts.iter().all(|part| matches!(part, crate::parser::StringPart::Text(_))))
        {
            return None;
        }
    }

    let output = if ordinary && second.is_some() {
        suffix_compare?;
        if third.is_some()
            || else_branch.is_some()
            || !companion::empty_unit_call(checker, call)
            || !continuation::matches_transfer(checker, *then_branch, propagation, false)
        {
            return None;
        }
        None
    } else if ordinary {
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
    } else if second.is_some() && companion::empty_unit_call(checker, call) {
        None
    } else {
        if suffix.is_some() {
            return None;
        }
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
                second,
                third,
                next_close: None,
                suffix,
                late_peers,
                call: descriptor.operand(),
                output,
                observation,
                member_observation,
                tail_output: if terminal_scalar.is_some() {
                    Some(checker.unit_expression(call))
                } else {
                    second.and(suffix_compare)
                },
                comparison_tail: second.is_some() && suffix_compare.is_some(),
            }),
        },
    ))
}

// Both controls must independently satisfy the same typed companion and
// exact close/return contract. The planner later checks real generation order.
fn sequential_result(
    checker: &Checker<'_>,
    item: crate::ast::ItemId,
    parameters: &[ValueParameter],
    elements: &[StatementId],
    requests: &mut BTreeMap<UnitExpressionId, bool>,
) -> Option<(UnitExpressionId, Site)> {
    let [prefix @ .., left, right, exit] = elements else {
        return None;
    };
    if prefix.len() != 4 {
        return None;
    }
    let view = |branch| {
        prefix
            .iter()
            .copied()
            .chain([branch, *exit])
            .collect::<Vec<_>>()
    };
    let (first, mut site) = result_site(
        checker,
        item,
        parameters,
        &view(*left),
        (false, true),
        requests,
    )?;
    let (second, other) = result_site(
        checker,
        item,
        parameters,
        &view(*right),
        (false, true),
        requests,
    )?;
    let row = site.result.as_mut()?;
    let next = other.result?;
    let selector = |id: UnitExpressionId| {
        let Expression::If {
            condition,
            else_branch: None,
            ..
        } = checker
            .parsed
            .ast()
            .expressions()
            .get(id.expression())
            .ok()?
            .payload()
        else {
            return None;
        };
        let (name, negated) = signed_boolean_name(checker, *condition, true)?;
        let place = checker.place(name).ok()??;
        (place.is_root()
            && parameters.iter().any(|p| {
                p.mode_marker.is_none() && checker.marker_symbol(p.name) == Some(&place.root())
            }))
        .then_some((place.root(), negated))
    };
    let first_selector = selector(first)?;
    let second_selector = selector(second)?;
    let (first_root, next_root) = match (row.third, next.third) {
        (Some((root, read)), Some((same_root, same_read)))
            if root == same_root
                && read.call == same_read.call
                && row.output.is_none()
                && next.output.is_none()
                && first_selector == (second_selector.0, false)
                && second_selector.1 =>
        {
            (row.second?.root, root)
        }
        _ => return None,
    };
    // Paired conditional columns share the proven inline carrier layout.
    if checker.typed.symbol_type(first_root)? != checker.typed.symbol_type(next_root)?
        || next.second.is_none()
        || first_selector == second_selector
        || first == second
        || row.call == next.call
        || row.propagation == next.propagation
        || ![row.call, next.call].into_iter().all(|id| {
            checker
                .typed
                .call(id)
                .is_some_and(|call| call.arguments().is_empty())
        })
    {
        return None;
    }
    row.next_close = Some(next.propagation);
    site.sequential = Some([first, second]);
    Some((second, site))
}
