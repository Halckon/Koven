//! CF-X02 source/typed validator driven by the real Unit registry.
//! The same exact checks authenticate the actual private planner seal and
//! the ordinary prepared resource handoff; host authority stays separate.
#[cfg(test)]
use crate::{
    name_resolution::ValidatedCompilationUnitNames, source::SourceMap,
    type_checking::TypeEnvironment,
};
use crate::{
    name_resolution::{
        CompilationUnitNames, SourceUnitId, SourceUnitInput, SymbolKind, UnitReferenceTarget,
        UnitSymbolId,
    },
    ownership_checking::{
        CompilationUnitOwnership, OwnershipDeferredReason, PreparedPartialResource, UnitDropPoint,
        UnitDropTarget, UnitOwnershipDeferredFact,
    },
    parser::{
        Expression, FunctionBody, FunctionForm, Item, NameMarker, ParsedFile, Statement,
        StringPart, VariableKind,
    },
    source::{SourceId, Span},
    type_checking::{
        BuiltinType, CallableResultSource, CompilationUnitTypes, NominalKind, ParameterMode,
        UnitCallTarget, UnitCallableTarget, UnitConstructionDescriptor, UnitConstructionTarget,
        UnitExpressionId, UnitItemId, UnitStatementId, UnitTypeId, UnitTypeKind,
    },
};

// Borrow the existing checked Unit construction roster, partitioned by source
// once before any Checker runs. Never rescan or rebuild it per candidate.
pub(in crate::ownership_checking) type SourceConstructions =
    std::collections::BTreeMap<UnitExpressionId, UnitConstructionDescriptor>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking) struct SourcePlan {
    pub callable: UnitItemId,
    pub resource: UnitTypeId,
    // Merge order: inner, then outer. Source condition order: outer, then inner.
    pub controls: [UnitExpressionId; 2],
    pub conditions: [UnitExpressionId; 2],
    pub selectors: [UnitSymbolId; 2],
    pub returned: UnitExpressionId,
    pub roots: [UnitSymbolId; 4], // A, sentinel, B, C, authored lexical order
    pub origins: [Span; 4],
    pub formations: [UnitExpressionId; 4],
    pub calls: [UnitExpressionId; 3], // inner true, inner false, outer false
    pub arguments: [UnitExpressionId; 3], // actual source Name operand of each sink
    pub arms: [UnitStatementId; 3],
    pub output: UnitExpressionId,
    pub output_arg: UnitExpressionId,
}

/// Verify the exact qualifying authored sources against their completed
/// checked type product, *separately* from planner and host proof. The latter
/// two remain mandatory for any future lowering capability.
#[cfg(test)]
pub(in crate::ownership_checking) fn source_matches(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    (typed, constructions): (&CompilationUnitTypes, &SourceConstructions),
    plan: &SourcePlan,
    evidence: (
        [UnitCallableTarget; 3],
        [SourceUnitId; 3],
        [UnitOwnershipDeferredFact; 2],
    ),
) -> bool {
    typed.is_compatible_with(sources, inputs, names, environment)
        && check(names.names(), typed, constructions, plan, evidence, |id| {
            let mut actual = inputs.iter().filter(|input| input.source_id() == id);
            let parsed = actual.next()?.parsed();
            actual.next().is_none().then_some(parsed)
        })
        .is_some()
}

// The Unit's guarded receipt is exclusive. Reuse actual validated typed
// descriptors with one source-index pass, then independently check source and
// exact product cleanup; no raw proof can replace those rows.
pub(super) fn published_matches(
    inputs: &[SourceUnitInput<'_>],
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &CompilationUnitOwnership,
    caller: UnitItemId,
    proof: &PreparedPartialResource,
) -> Option<()> {
    let guarded = proof.guarded_complementary()?;
    let third = guarded.third_sibling()?;
    let second = proof.additional_column()?;
    let (root, formation, origin) = third.birth();
    let (arm, call, arg, callee, sibling) = third.delivery();
    let (inner_arms, output_arg) = third.source_boundary();
    let [first_arg, second_arg] = proof.guarded_arguments()?;
    let targets = [proof.callee(), second.callee(), callee];
    let index = names.index();
    let sink = |target| {
        let UnitCallableTarget::Declaration(id) = target else {
            return None;
        };
        let declaration = index.declarations().get(id.index())?;
        (declaration.id() == id).then_some(declaration.source_unit())
    };
    let sinks = [sink(targets[0])?, sink(targets[1])?, sink(targets[2])?];
    if sibling != sinks[2] {
        return None;
    }
    let [a, p, b] = guarded.roots();
    let [fa, fp, fb] = guarded.formations();
    let [oa, op, ob] = guarded.origins();
    let controls = [proof.control(), guarded.outer()];
    let plan = SourcePlan {
        callable: caller,
        resource: proof.resource(),
        controls,
        conditions: guarded.conditions(),
        selectors: guarded.selectors(),
        returned: proof.returned(),
        roots: [a, p, b, root],
        origins: [oa, op, ob, origin],
        formations: [fa, fp, fb, formation],
        calls: [proof.call(), second.call(), call],
        arguments: [first_arg, second_arg, arg],
        arms: [inner_arms[0], inner_arms[1], arm],
        output: guarded.output(),
        output_arg,
    };
    let markers: [UnitOwnershipDeferredFact; 2] = owned.deferred().try_into().ok()?;
    let mut constructions = SourceConstructions::new();
    for row in typed
        .constructions()
        .iter()
        .filter(|row| row.expression().source_unit() == caller.source_unit())
    {
        if constructions
            .insert(row.expression(), row.clone())
            .is_some()
        {
            return None;
        }
    }
    // Lookup-only table keyed on full SourceId (including SourceMap
    // identity). No ordering or emitted order depends on this table.
    let mut parsed = std::collections::HashMap::new();
    for input in inputs {
        if parsed.insert(input.source_id(), input.parsed()).is_some() {
            return None;
        }
    }
    check(
        names,
        typed,
        &constructions,
        &plan,
        (targets, sinks, markers),
        |id| parsed.get(&id).copied(),
    )?;
    let file = parsed.get(&oa.source_id())?;
    let body_span = file.ast().items().get(caller.item()).ok()?.span();
    let literal = file
        .ast()
        .expressions()
        .get(output_arg.expression())
        .ok()?
        .span();
    let output_point = UnitDropPoint::CallReturn(plan.output);
    let lexical = UnitDropPoint::ControlTransfer(plan.returned);
    let temporary = UnitDropTarget::Temporary(output_arg);
    let sentinel = proof.ordinary()?;
    owned
        .drops()
        .iter()
        .copied()
        .filter(|drop| {
            let at = drop.value_origin();
            matches!(drop.target(),UnitDropTarget::Named(root) if plan.roots.contains(&root))
                || drop.target() == temporary
                || drop.point() == output_point
                || drop.point() == lexical
                || (at.source_id() == body_span.source_id()
                    && at.start() >= body_span.start()
                    && at.end() <= body_span.end())
        })
        .map(|drop| {
            (
                drop.point(),
                drop.target(),
                drop.value_origin(),
                drop.is_conditional_temporary(),
            )
        })
        .eq([
            (output_point, temporary, literal, false),
            (
                sentinel.point(),
                sentinel.target(),
                sentinel.value_origin(),
                false,
            ),
        ])
        .then_some(())
}

pub(in crate::ownership_checking) fn check<'a>(
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    constructions: &SourceConstructions,
    plan: &SourcePlan,
    (targets, sinks, markers): (
        [UnitCallableTarget; 3],
        [SourceUnitId; 3],
        [UnitOwnershipDeferredFact; 2],
    ),
    parsed_at: impl Fn(SourceId) -> Option<&'a ParsedFile>,
) -> Option<()> {
    let unit = plan.callable.source_unit();
    let index = names.index();
    let file = |unit: SourceUnitId| {
        let source = index.source_units().get(unit.index())?;
        if source.id() != unit {
            return None;
        }
        let parsed = parsed_at(source.source_id())?;
        (parsed.source_id() == source.source_id()).then_some(parsed)
    };
    let parsed = file(unit)?;
    let sink_files = [file(sinks[0])?, file(sinks[1])?, file(sinks[2])?];
    let physical = [
        parsed.source_id(),
        sink_files[0].source_id(),
        sink_files[1].source_id(),
        sink_files[2].source_id(),
    ];
    if physical
        .iter()
        .enumerate()
        .any(|(i, id)| physical[..i].contains(id))
    {
        return None;
    }
    let ast = parsed.ast();
    let resolution = names.source_units().get(unit.index())?.resolution();
    let symbol_at = |span, kind| {
        let mut rows = resolution
            .symbols()
            .iter()
            .filter(|row| row.span() == span && row.kind() == kind && !row.is_synthetic());
        let row = rows.next()?;
        rows.next()
            .is_none()
            .then_some(UnitSymbolId::new(unit, row.id()))
    };
    let symbol_name = |name: NameMarker, kind| {
        let NameMarker::Present(span) = name else {
            return None;
        };
        symbol_at(span, kind)
    };
    let qualify = |expr| UnitExpressionId::new(unit, expr);
    let node = |expr: UnitExpressionId| {
        if expr.source_unit() != unit {
            return None;
        }
        ast.expressions().get(expr.expression()).ok()
    };
    let name_ref = |expr, root| {
        let node = node(expr)?;
        (matches!(node.payload(), Expression::Name)
            && matches!(names.references_at(unit, node.span()), [row]
                       if row.target() == &UnitReferenceTarget::Symbol(root)))
        .then_some(())
    };
    let literal = |expr| {
        matches!(node(expr)?.payload(), Expression::String{parts,..}
            if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
        .then_some(())
    };
    let string = typed.types().builtin(BuiltinType::String)?;
    let boolean = typed.types().builtin(BuiltinType::Boolean)?;
    let void = typed.types().builtin(BuiltinType::Unit)?;
    let [a, _, b, c] = plan.roots;
    if plan
        .roots
        .iter()
        .enumerate()
        .any(|(i, root)| root.source_unit() != unit || plan.roots[..i].contains(root))
        || plan.selectors[0] == plan.selectors[1]
        || plan
            .selectors
            .iter()
            .any(|root| root.source_unit() != unit || plan.roots.contains(root))
        || plan
            .origins
            .iter()
            .any(|span| span.source_id() != parsed.source_id())
        || plan
            .origins
            .windows(2)
            .any(|pair| pair[0].end() > pair[1].start())
        || markers.iter().zip(plan.controls).any(|(marker, control)| {
            marker.expression() != control
                || marker.reason() != OwnershipDeferredReason::ResourceLifetime
        })
        || plan.controls[0] == plan.controls[1]
        || sinks
            .iter()
            .enumerate()
            .any(|(i, sink)| *sink == unit || sinks[..i].contains(sink))
        || targets
            .iter()
            .enumerate()
            .any(|(i, target)| targets[..i].contains(target))
    {
        return None;
    }
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = typed.types().get(plan.resource)?
    else {
        return None;
    };
    let guard_class = *declaration;
    let nominal = typed.signatures().declaration(guard_class)?.nominal()?;
    let class = index.declarations().get(guard_class.index())?;
    if !arguments.is_empty()
        || nominal.kind() != NominalKind::Class
        || typed.is_resource_type(plan.resource) != Some(true)
        || class.id() != guard_class
        || class.source_unit() != unit
        || !parsed.roots().contains(&class.root())
        || class.name_span().source_id() != parsed.source_id()
    {
        return None;
    }
    let caller = plan.callable.item();
    let declarations = index.declarations();
    let start = declarations.partition_point(|row| row.source_unit() < unit);
    let end = declarations.partition_point(|row| row.source_unit() <= unit);
    let mut rows = declarations
        .get(start..end)?
        .iter()
        .filter(|row| row.root() == caller && row.kind() == SymbolKind::Function);
    let declaration = rows.next()?;
    if rows.next().is_some() || !parsed.roots().contains(&caller) {
        return None;
    }
    let sig = typed
        .signatures()
        .declaration(declaration.id())?
        .callable()?;
    let [first, second] = sig.parameters() else {
        return None;
    };
    if !sig.has_body()
        || sig.receiver().is_some()
        || !sig.type_parameters().is_empty()
        || sig.return_type() != void
        || [first, second]
            .iter()
            .zip(plan.selectors)
            .any(|(param, root)| {
                param.symbol() != Some(root)
                    || param.mode() != ParameterMode::Borrow
                    || param.ty() != boolean
            })
    {
        return None;
    }
    let Item::Function {
        parameters,
        type_parameters,
        extension_receiver: None,
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = ast.items().get(caller).ok()?.payload()
    else {
        return None;
    };
    let [s, t] = parameters.as_slice() else {
        return None;
    };
    if !type_parameters.is_empty()
        || s.mode_marker.is_some()
        || t.mode_marker.is_some()
        || [
            symbol_name(s.name, SymbolKind::ValueParameter)?,
            symbol_name(t.name, SymbolKind::ValueParameter)?,
        ] != plan.selectors
    {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [one, two, three, four, outer, printed, returned] = elements.as_slice() else {
        return None;
    };
    for (i, statement) in [*one, *two, *three, *four].into_iter().enumerate() {
        let Statement::LocalVariable { declaration } =
            ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            name,
            kind: VariableKind::Val,
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let form = qualify(*initializer);
        if *name != NameMarker::Present(plan.origins[i])
            || symbol_name(*name, SymbolKind::Variable)? != plan.roots[i]
            || form != plan.formations[i]
            || typed.symbol_type(plan.roots[i]) != Some(plan.resource)
        {
            return None;
        }
        let ctor = constructions.get(&form)?;
        let [arg] = ctor.arguments() else {
            return None;
        };
        if ctor.expression() != form
            || ctor.target() != UnitConstructionTarget::Nominal(guard_class)
            || !ctor.instance().type_arguments().is_empty()
            || ctor.result_type() != plan.resource
            || typed.expression_type(arg.argument()) != Some(string)
            || arg.parameter_index() != 0
            || arg.evaluation_index() != 0
            || arg.parameter_type() != string
        {
            return None;
        }
        literal(arg.argument())?;
    }
    let expr = |statement| {
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        Some(qualify(*expression))
    };
    let arm = |statement| {
        let Statement::ControlBody { elements } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        expr(*only)
    };
    if expr(*outer)? != plan.controls[1]
        || expr(*printed)? != plan.output
        || expr(*returned)? != plan.returned
        || !matches!(
            node(plan.returned)?.payload(),
            Expression::Return { value: None, .. }
        )
    {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = node(plan.controls[1])?.payload()
    else {
        return None;
    };
    let outer_false = *other;
    if qualify(*condition) != plan.conditions[0] || arm(*then_branch)? != plan.controls[0] {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = node(plan.controls[0])?.payload()
    else {
        return None;
    };
    if qualify(*condition) != plan.conditions[1]
        || [*then_branch, *other, outer_false].map(|id| UnitStatementId::new(unit, id)) != plan.arms
        || [arm(*then_branch)?, arm(*other)?, arm(outer_false)?] != plan.calls
    {
        return None;
    }
    for (condition, root) in plan.conditions.into_iter().zip(plan.selectors) {
        name_ref(condition, root)?;
        if typed.expression_type(condition) != Some(boolean) {
            return None;
        }
    }
    let source_argument = |expression| {
        let Expression::Call { arguments, .. } = node(expression)?.payload() else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        (arg.named_prefix.is_none() && arg.mode_marker.is_none()).then_some(qualify(arg.value))
    };
    for (i, root) in [a, b, c].into_iter().enumerate() {
        let call = plan.calls[i];
        let arg = source_argument(call)?;
        if arg != plan.arguments[i] || typed.expression_type(arg) != Some(plan.resource) {
            return None;
        }
        name_ref(arg, root)?;
        let UnitCallableTarget::Declaration(target) = targets[i] else {
            return None;
        };
        let sink = index.declarations().get(target.index())?;
        let owner = sink_files[i];
        if sink.id() != target
            || sink.source_unit() != sinks[i]
            || sink.kind() != SymbolKind::Function
            || !matches!(
                owner.ast().items().get(sink.root()).ok()?.payload(),
                Item::Function { .. } | Item::Modified { .. }
            )
            || sink.name_span().source_id() != owner.source_id()
        {
            return None;
        }
        let sig = typed.signatures().declaration(target)?.callable()?;
        let [formal] = sig.parameters() else {
            return None;
        };
        if !sig.has_body()
            || sig.receiver().is_some()
            || !sig.type_parameters().is_empty()
            || sig.return_type() != void
            || formal.mode() != ParameterMode::Value
            || formal.ty() != plan.resource
        {
            return None;
        }
        let checked = typed.call(call)?;
        let [mapped] = checked.arguments() else {
            return None;
        };
        if checked.expression() != call
            || checked.target() != UnitCallTarget::Declaration(target)
            || checked.receiver().is_some()
            || !checked.instance().type_arguments().is_empty()
            || checked.aborts()
            || checked.return_type() != void
            || mapped.argument_index() != 0
            || mapped.parameter_index() != 0
            || mapped.mode() != ParameterMode::Value
            || mapped.parameter_type() != plan.resource
            || mapped.crosses_thread()
        {
            return None;
        }
    }
    let output = typed.call(plan.output)?;
    let [argument] = output.arguments() else {
        return None;
    };
    if source_argument(plan.output)? != plan.output_arg
        || typed.expression_type(plan.output_arg) != Some(string)
        || output.expression() != plan.output
        || !matches!(output.target(), UnitCallTarget::External(_))
        || !output.prints_line()
        || output.aborts()
        || output.receiver().is_some()
        || output.return_type() != void
        || output.result_source() != CallableResultSource::Owned
        || argument.mode() != ParameterMode::Borrow
        || argument.argument_index() != 0
        || argument.parameter_index() != 0
        || argument.parameter_type() != string
        || argument.crosses_thread()
    {
        return None;
    }
    literal(plan.output_arg)
}
