//! Source-side authentication for the sealed two-level nullable owner route.
//! The normal subset precheck and SSA / LLVM verification remain mandatory.
use super::{RefineBody, RefineInputs};
use crate::ssa::model::{FunctionId, SsaTypeId};
use lang_frontend::{
    ast::StatementId,
    name_resolution::UnitSymbolId,
    ownership_checking::{
        OwnershipDeferredReason, PreparedNullableLexicalResource, UnitDropPoint, UnitDropTarget,
    },
    parser::{Expression, Statement, StringPart},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ParameterMode, UnitCallTarget,
        UnitCallableTarget, UnitExpressionId, UnitItemId, UnitTypeKind,
    },
};

#[derive(Clone, Copy)]
pub(in crate::ssa) struct Input<'a> {
    pub(in crate::ssa) proof: &'a PreparedNullableLexicalResource,
    pub(in crate::ssa) nullable: SsaTypeId,
    pub(in crate::ssa) resource: SsaTypeId,
    pub(in crate::ssa) callee: FunctionId,
}

pub(super) fn authenticates(inputs: &RefineInputs<'_>) -> bool {
    checked(inputs).is_some()
}

fn checked(inputs: &RefineInputs<'_>) -> Option<()> {
    let Input { proof, callee, .. } = inputs.nullable_lexical_resource?;
    let typed = inputs.typed;
    let ast = inputs.parsed.ast();
    let source = inputs.source_unit;
    let root = proof.root();
    let item = inputs.function_item?;
    let body = proof.body();
    let nullable = proof.nullable_type();
    let resource = proof.resource();
    let bool_ty = typed.types().builtin(BuiltinType::Boolean)?;
    let unit_ty = typed.types().builtin(BuiltinType::Unit)?;
    if proof.callable() != UnitItemId::new(source, item)
        || root.source_unit() != source
        || body.source_unit() != source
        || proof.exit() != UnitDropPoint::AfterStatement(body)
        || !matches!(inputs.body, RefineBody::Block(id) if id == body.statement())
        || inputs.return_type != unit_ty
        || inputs.receiver.is_some()
        || inputs.static_self.is_some()
        || inputs.borrow_return.is_some()
        || inputs.carrier_return.is_some()
        || !inputs.substitutions.is_empty()
        || !inputs.callables.is_empty()
        || inputs.partial_resource.is_some()
        || inputs.when_resource.is_some()
        || inputs.loop_resource.is_some()
        || inputs.indexed_borrow_preparation.is_some()
        || inputs.direct_capture_worker.is_some()
        || inputs
            .direct_capture_calls
            .is_some_and(|rows| !rows.is_empty())
        || inputs
            .owned
            .selected_owned_function(proof.callable())
            .is_some()
        || inputs
            .owned
            .nullable_owned_loop(inputs.typed, proof.callable())
            .is_some()
        || inputs
            .owned
            .scoped_nested_callable(proof.callable())
            .is_some()
        || inputs
            .owned
            .conditional_break(inputs.typed, proof.callable())
            .is_some()
        || inputs.owned.requires_named_owned_body(proof.callable())
        || inputs.constant_owned.is_some()
        || inputs.rotating.is_some()
        || inputs.mixed_owned_break.is_some()
        || inputs.mixed_owned_wrapper.is_some()
        || inputs.alternative_owned.is_some()
        || inputs.guarded_captures.is_some()
        || inputs.previous_choices.is_some()
        || proof.outer_present_arm() != 0
        || proof.inner_consumed_arm() != 0
        || typed.symbol_type(root) != Some(nullable)
        || typed.types().get(nullable) != Some(&UnitTypeKind::Nullable(resource))
        || typed.copyability(resource) != Copyability::MoveOnly
        || typed.is_resource_type(resource) != Some(true)
        || proof.marker().expression() != proof.inner()
        || proof.marker().reason() != OwnershipDeferredReason::ResourceLifetime
    {
        return None;
    }
    let [owner, flag] = inputs.parameters.as_slice() else {
        return None;
    };
    if *owner != root
        || *flag == root
        || flag.source_unit() != source
        || inputs.modes != [ParameterMode::Value, ParameterMode::Borrow]
        || typed.symbol_type(*flag) != Some(bool_ty)
    {
        return None;
    }
    let source_names = inputs
        .names
        .names()
        .source_units()
        .get(source.index())?
        .resolution();
    if source_names.symbols().get(root.symbol().index())?.span() != proof.original() {
        return None;
    }
    let removed = proof.removed_null_drop();
    if removed.target() != UnitDropTarget::Named(root)
        || removed.point()
            != (UnitDropPoint::BranchExit {
                control: proof.outer(),
                branch: 1,
            })
        || removed.value_origin() != proof.original()
        || removed.is_conditional_temporary()
        || inputs
            .owned
            .drops()
            .iter()
            .any(|row| row.target() == UnitDropTarget::Named(root))
    {
        return None;
    }
    let expr = |id: UnitExpressionId| {
        (id.source_unit() == source)
            .then(|| ast.expressions().get(id.expression()).ok())
            .flatten()
    };
    let stmt_expression = |id: StatementId| match ast.statements().get(id).ok()?.payload() {
        Statement::Expression { expression } => Some(UnitExpressionId::new(source, *expression)),
        _ => None,
    };
    let elements = |id: StatementId| match ast.statements().get(id).ok()?.payload() {
        Statement::Block { elements } | Statement::ControlBody { elements } => {
            Some(elements.as_slice())
        }
        _ => None,
    };
    let [outer_stmt] = elements(body.statement())? else {
        return None;
    };
    if stmt_expression(*outer_stmt)? != proof.outer() {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = expr(proof.outer())?.payload()
    else {
        return None;
    };
    if UnitExpressionId::new(source, *condition) != proof.null_condition() {
        return None;
    }
    let null_test = typed.null_comparison(proof.null_condition())?;
    if null_test.symbol() != root
        || null_test.nullable_type() != nullable
        || !null_test.non_null_when_true()
    {
        return None;
    }
    let [inner_stmt, output_stmt] = elements(*then_branch)? else {
        return None;
    };
    if stmt_expression(*inner_stmt)? != proof.inner()
        || stmt_expression(*output_stmt)? != proof.output()
    {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = expr(proof.inner())?.payload()
    else {
        return None;
    };
    if UnitExpressionId::new(source, *condition) != proof.bool_condition()
        || stmt_expression(*then_branch)? != proof.call()
    {
        return None;
    }
    let cond = expr(proof.bool_condition())?;
    let symbol = |span: lang_frontend::source::Span| -> Option<UnitSymbolId> {
        let [row] = inputs.names.names().references_at(source, span) else {
            return None;
        };
        match row.target() {
            lang_frontend::name_resolution::UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
            _ => None,
        }
    };
    if !matches!(cond.payload(), Expression::Name)
        || symbol(cond.span())? != *flag
        || typed.expression_type(proof.bool_condition()) != Some(bool_ty)
    {
        return None;
    }
    let Expression::Call { arguments, .. } = expr(proof.call())?.payload() else {
        return None;
    };
    let [arg] = arguments.as_slice() else {
        return None;
    };
    if UnitExpressionId::new(source, arg.value) != proof.argument()
        || !matches!(expr(proof.argument())?.payload(), Expression::Name)
        || symbol(expr(proof.argument())?.span())? != root
        || inputs.narrowed_owner_delivery(proof.call(), proof.argument(), resource) != Some(root)
    {
        return None;
    }
    let call = typed.call(proof.call())?;
    let UnitCallTarget::Declaration(declared) = call.target() else {
        return None;
    };
    let [mapped] = call.arguments() else {
        return None;
    };
    if proof.callee() != UnitCallableTarget::Declaration(declared)
        || call.receiver().is_some()
        || call.aborts()
        || call.return_type() != unit_ty
        || call.result_source() != CallableResultSource::Owned
        || mapped.argument_index() != 0
        || mapped.parameter_index() != 0
        || mapped.mode() != ParameterMode::Value
        || mapped.parameter_type() != resource
        || mapped.crosses_thread()
        || !inputs.owned.call_site_was_entered(proof.call())
        || inputs.owned.call_may_dispatch(proof.call()) != Some(true)
        || !inputs.owned.call_argument_completed(proof.argument())
    {
        return None;
    }
    let site = inputs
        .source_plan
        .call_site(inputs.source_token, proof.call())?;
    let key = site.dispatch_key()?;
    if key.is_specialized()
        || key.target() != proof.callee()
        || !site.delegation().is_empty()
        || inputs.function_ids.get(key) != Some(&callee)
    {
        return None;
    }
    let Expression::Call { arguments, .. } = expr(proof.output())?.payload() else {
        return None;
    };
    let [arg] = arguments.as_slice() else {
        return None;
    };
    let Expression::String { parts } = ast.expressions().get(arg.value).ok()?.payload() else {
        return None;
    };
    let output = typed.call(proof.output())?;
    let [mapping] = output.arguments() else {
        return None;
    };
    if !parts.iter().all(|part| matches!(part, StringPart::Text(_)))
        || !matches!(output.target(), UnitCallTarget::External(_))
        || !output.prints_line()
        || output.receiver().is_some()
        || output.aborts()
        || output.return_type() != unit_ty
        || mapping.mode() != ParameterMode::Borrow
        || mapping.argument_index() != 0
        || mapping.parameter_index() != 0
        || mapping.parameter_type() != typed.types().builtin(BuiltinType::String)?
        || mapping.crosses_thread()
        || !inputs.owned.call_site_was_entered(proof.output())
        || inputs.owned.call_may_dispatch(proof.output()) != Some(true)
        || !inputs
            .owned
            .call_argument_completed(UnitExpressionId::new(source, arg.value))
    {
        return None;
    }
    [proof.outer(), proof.inner(), proof.call(), proof.output()]
        .into_iter()
        .all(|id| typed.expression_falls_through(id) == Some(true))
        .then_some(())
}
