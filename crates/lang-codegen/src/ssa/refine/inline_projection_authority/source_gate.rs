//! Shared source-only boundary for the one ordinary VPL-01 formation.
//! Both the eventual precheck and the physical planner must use this gate.
use super::*;
use crate::ssa::refine::{RefineBody, RefineInputs};
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::UnitVpl01Receipt,
    parser::{Item, NameMarker, Statement, VariableKind},
    type_checking::{UnitCallableTarget, UnitItemId},
};

/// Select only an actual top-level call, before any caller CFG can have been
/// introduced. A local root requires its actual completed original binding as
/// the sole prefix. Later statements still use the normal body checker.
pub(in crate::ssa::refine) fn select<'a>(
    inputs: &'a RefineInputs<'_>,
) -> Option<&'a UnitVpl01Receipt> {
    if inputs.receiver.is_some()
        || inputs.function_owner.is_some()
        || inputs.constant_owned.is_some()
        || !inputs.substitutions.is_empty()
        || inputs.static_self.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || inputs.nullable_lexical_resource.is_some()
        || inputs.when_resource.is_some()
        || inputs.partial_resource.is_some()
        || inputs.loop_resource.is_some()
        || inputs.indexed_borrow_preparation.is_some()
        || inputs.direct_capture_worker.is_some()
        || inputs.direct_field_view.is_some()
        || inputs.rotating.is_some()
        || inputs.mixed_owned_break.is_some()
        || inputs.mixed_owned_wrapper.is_some()
        || inputs.alternative_owned.is_some()
        || !inputs.callables.is_empty()
    {
        return None;
    }
    let item = inputs.function_item?;
    let function = UnitItemId::new(inputs.source_unit, item);
    let proof = inputs.owned.vpl01_in_function(inputs.typed, function)?;
    let site = proof.site();
    let int = inputs.typed.types().builtin(BuiltinType::Int)?;
    let unit = inputs.typed.types().builtin(BuiltinType::Unit)?;
    if proof.function() != function
        || site.source != inputs.parsed.source_id()
        || site.call.source_unit() != inputs.source_unit
        || site.operand.source_unit() != inputs.source_unit
        || site.parent.source_unit() != inputs.source_unit
        || site.root.source_unit() != inputs.source_unit
        || inputs.return_type != unit
        || inputs.typed.expression_type(site.call) != Some(unit)
    {
        return None;
    }
    let RefineBody::Block(body) = inputs.body else {
        return None;
    };
    let ast = inputs.parsed.ast();
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    let root_entry = inputs
        .parameters
        .iter()
        .position(|&symbol| symbol == site.root);
    let offset = if let Some(index) = root_entry {
        if inputs.modes.get(index) != Some(&ParameterMode::Inout)
            || proof.local_formation().is_some()
        {
            return None;
        }
        0
    } else {
        let (root_name, initializer, initializer_span) = proof.local_formation()?;
        if site.index.is_none() || initializer.source_unit() != inputs.source_unit {
            return None;
        }
        let Statement::LocalVariable { declaration } =
            ast.statements().get(*elements.first()?).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val | VariableKind::Var,
            name: NameMarker::Present(name),
            initializer: written,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        if *name != root_name
            || *written != initializer.expression()
            || ast.expressions().get(*written).ok()?.span() != initializer_span
            || !linear_constructor(inputs, *written)
        {
            return None;
        }
        1
    };
    let Statement::Expression { expression } =
        ast.statements().get(*elements.get(offset)?).ok()?.payload()
    else {
        return None;
    };
    if *expression != site.call.expression() {
        return None;
    }
    let call = ast.expressions().get(*expression).ok()?;
    if call.span() != proof.end() {
        return None;
    }
    let Expression::Call { arguments, .. } = call.payload() else {
        return None;
    };
    if let Some(index) = site.index {
        if index.source_unit() != inputs.source_unit || !linear_int(inputs, index.expression(), int)
        {
            return None;
        }
    }
    if proof.receiver() {
        let [argument] = arguments.as_slice() else {
            return None;
        };
        if argument.mode_marker.is_some()
            || argument.named_prefix.is_some()
            || !linear_int(inputs, argument.value, int)
        {
            return None;
        }
    } else {
        let call = inputs.typed.call(site.call)?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return None;
        };
        if call.receiver().is_some()
            || call.borrow_return().is_some()
            || call.aborts()
            || !call.instance().type_arguments().is_empty()
            || call.arguments().len() != arguments.len()
        {
            return None;
        }
        let token = inputs
            .source_plan
            .registered_direct_source(inputs.source_token, site.call)?;
        let key = inputs.source_plan.source(token)?;
        if key.target() != UnitCallableTarget::Declaration(target)
            || key.is_specialized()
            || !inputs.function_ids.contains_key(key)
        {
            return None;
        }
        if !same_source_declaration(inputs, target) {
            return None;
        }
        let mut selected = false;
        for formal in call.arguments() {
            let written = arguments.get(formal.argument_index())?;
            let id = UnitExpressionId::new(inputs.source_unit, written.value);
            if !inputs.owned.call_argument_completed(id) {
                return None;
            }
            if formal.mode() == ParameterMode::Inout {
                if selected || id != site.operand {
                    return None;
                }
                selected = true;
            } else if formal.mode() != ParameterMode::Value
                || formal.parameter_type() != int
                || !linear_int(inputs, written.value, int)
            {
                return None;
            }
        }
        if !selected {
            return None;
        }
    }
    Some(proof)
}

/// Constructor expressions and supplied scalar atoms cannot introduce a
/// caller block. This is not an admission rule for these expressions: the
/// ordinary checker still validates each initializer and each argument.
fn linear_constructor(inputs: &RefineInputs<'_>, root: ExpressionId) -> bool {
    let mut pending = vec![root];
    while let Some(expression) = pending.pop() {
        let id = UnitExpressionId::new(inputs.source_unit, expression);
        if inputs.typed.expression_falls_through(id) != Some(true) {
            return false;
        }
        let ast = inputs.parsed.ast().expressions();
        let Ok(node) = ast.get(expression) else {
            return false;
        };
        match node.payload() {
            Expression::Name | Expression::Literal(_) => {}
            Expression::Group { expression } => pending.push(*expression),
            Expression::Call {
                callee, arguments, ..
            } if ast
                .get(*callee)
                .is_ok_and(|node| matches!(node.payload(), Expression::Name))
                && arguments
                    .iter()
                    .all(|arg| arg.mode_marker.is_none() && arg.named_prefix.is_none()) =>
            {
                pending.extend(arguments.iter().map(|arg| arg.value));
            }
            _ => return false,
        }
    }
    true
}

/// The approved slice uses an ordinary authored declaration in this source,
/// including scalar helpers evaluated around the exclusive operand.
fn same_source_declaration(inputs: &RefineInputs<'_>, target: DeclarationId) -> bool {
    inputs
        .names
        .names()
        .index()
        .declarations()
        .get(target.index())
        .is_some_and(|row| row.id() == target && row.source_unit() == inputs.source_unit)
}

/// Permit integer atoms, and ordinary direct scalar calls on atoms, without
/// allocating caller control-flow blocks. In particular a later scalar call
/// may have user-visible effects: the reserved indexed operand's bounds
/// check must precede that call.
fn linear_int(inputs: &RefineInputs<'_>, root: ExpressionId, int: UnitTypeId) -> bool {
    let mut pending = vec![root];
    while let Some(expression) = pending.pop() {
        let id = UnitExpressionId::new(inputs.source_unit, expression);
        if inputs.typed.expression_type(id) != Some(int)
            || inputs.typed.expression_falls_through(id) != Some(true)
        {
            return false;
        }
        let ast = inputs.parsed.ast().expressions();
        let Ok(node) = ast.get(expression) else {
            return false;
        };
        match node.payload() {
            Expression::Name | Expression::Literal(LiteralKind::Integer(_)) => {}
            Expression::Group { expression } => pending.push(*expression),
            Expression::Call {
                callee, arguments, ..
            } => {
                let Some(call) = inputs.typed.call(id) else {
                    return false;
                };
                let UnitCallTarget::Declaration(target) = call.target() else {
                    return false;
                };
                let Some(token) = inputs
                    .source_plan
                    .registered_direct_source(inputs.source_token, id)
                else {
                    return false;
                };
                let Some(key) = inputs.source_plan.source(token) else {
                    return false;
                };
                if !ast
                    .get(*callee)
                    .is_ok_and(|node| matches!(node.payload(), Expression::Name))
                    || call.receiver().is_some()
                    || call.borrow_return().is_some()
                    || call.aborts()
                    || call.return_type() != int
                    || key.is_specialized()
                    || key.target() != UnitCallableTarget::Declaration(target)
                    || !same_source_declaration(inputs, target)
                    || !inputs.function_ids.contains_key(key)
                    || call.arguments().len() != arguments.len()
                    // An unmarked Int formal is Borrow at the language level.
                    // The ordinary helper lowering owns and retires its synchronous
                    // scalar argument loan before the helper result is returned.
                    // This is not an additional loan of the VPL root: restrict
                    // every mapped formal/actual to the same Copyable Int.
                    || inputs.typed.copyability(int) != lang_frontend::type_checking::Copyability::Copyable
                    || !call.arguments().iter().all(|arg| {
                        matches!(arg.mode(), ParameterMode::Borrow | ParameterMode::Value)
                            && arg.parameter_type() == int
                            && !arg.crosses_thread()
                            && arguments.get(arg.argument_index()).is_some_and(|written| {
                                let id = UnitExpressionId::new(inputs.source_unit, written.value);
                                inputs.typed.expression_type(id) == Some(int)
                                    && inputs.owned.call_argument_completed(id)
                            })
                    })
                    || !arguments
                        .iter()
                        .all(|arg| arg.mode_marker.is_none() && arg.named_prefix.is_none())
                {
                    return false;
                }
                pending.extend(arguments.iter().map(|arg| arg.value));
            }
            _ => return false,
        }
    }
    true
}
