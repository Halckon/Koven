//! RCB05 source admission prototype. No route or ABI is enabled by this proof.
//! The real plan and independent SSA identity verifier must consume the same
//! source identities before this module may be promoted out of test-only use.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{ScopeKind, SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, OwnershipBindingKind, UnitCallableOrigin,
        UnitClosureCaptureSource, UnitDropFact, UnitDropPoint, UnitDropTarget,
        UnitValueDeliveryKind, UnitValueDeliverySource,
    },
    parser::{
        Expression, FunctionBody, FunctionForm, ParameterModeMarker, Statement, StringPart,
        VariableKind,
    },
    type_checking::{
        BuiltinType, CallableResultSource, ParameterMode, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallDescriptor, UnitConstructionTarget,
        UnitStatementId,
    },
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct SourceAuthority {
    pub(in crate::ssa) declaration: DeclarationId,
    pub(in crate::ssa) formal: UnitSymbolId,
    pub(in crate::ssa) returned_formal: UnitExpressionId,
    pub(in crate::ssa) return_site: UnitExpressionId,
    pub(in crate::ssa) concrete: UnitTypeId,
    pub(in crate::ssa) ingress: UnitExpressionId,
    pub(in crate::ssa) operand: UnitExpressionId,
    pub(in crate::ssa) formation: UnitExpressionId,
    pub(in crate::ssa) captured: UnitSymbolId,
    pub(in crate::ssa) constructor: UnitExpressionId,
    pub(in crate::ssa) capture_reference: UnitExpressionId,
    pub(in crate::ssa) member_read: UnitExpressionId,
    pub(in crate::ssa) projected_field: UnitSymbolId,
    pub(in crate::ssa) print_call: UnitExpressionId,
    pub(in crate::ssa) tail_call: UnitExpressionId,
    pub(in crate::ssa) lexical_scope: UnitStatementId,
    pub(in crate::ssa) prior: Option<UnitSymbolId>,
    pub(in crate::ssa) holder: UnitSymbolId,
    pub(in crate::ssa) reads: [UnitExpressionId; 2],
    pub(in crate::ssa) drop: UnitDropFact,
}

/// Built once for the actual Unit. Duplicates are retained rather than selected.
pub(in crate::ssa) struct SourceIndex<'a> {
    names: &'a ValidatedCompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    owned: &'a dyn UnitLoweringFacts,
    binders: HashMap<(SourceUnitId, Span), Vec<UnitSymbolId>>,
    references: HashMap<UnitSymbolId, Vec<(SourceUnitId, Span)>>,
    declarations: HashMap<DeclarationId, Vec<(SourceUnitId, Span)>>,
    calls: HashMap<UnitExpressionId, Vec<usize>>,
    ingress: HashMap<DeclarationId, Vec<UnitExpressionId>>,
    captures: HashMap<UnitExpressionId, Vec<usize>>,
    deliveries: HashMap<(UnitExpressionId, UnitExpressionId), Vec<usize>>,
    named_drops: HashMap<UnitSymbolId, Vec<usize>>,
    origins: HashMap<UnitExpressionId, Vec<usize>>,
    formed: HashSet<UnitSymbolId>,
}

impl<'a> SourceIndex<'a> {
    pub(in crate::ssa) fn build(
        names: &'a ValidatedCompilationUnitNames,
        typed: &'a CompilationUnitTypes,
        owned: &'a dyn UnitLoweringFacts,
    ) -> Self {
        let mut out = Self {
            names,
            typed,
            owned,
            binders: Default::default(),
            references: Default::default(),
            declarations: Default::default(),
            calls: Default::default(),
            ingress: Default::default(),
            captures: Default::default(),
            deliveries: Default::default(),
            named_drops: Default::default(),
            origins: Default::default(),
            formed: Default::default(),
        };
        for unit in names.names().source_units() {
            let source = unit.source_unit();
            for symbol in unit
                .resolution()
                .symbols()
                .iter()
                .filter(|s| !s.is_synthetic())
            {
                out.binders
                    .entry((source, symbol.span()))
                    .or_default()
                    .push(UnitSymbolId::new(source, symbol.id()));
            }
        }
        for row in names.names().references() {
            let location = (row.source_unit(), row.span());
            match row.target() {
                UnitReferenceTarget::Symbol(s) => {
                    out.references.entry(*s).or_default().push(location)
                }
                UnitReferenceTarget::Symbols(symbols) => {
                    for s in symbols {
                        out.references.entry(*s).or_default().push(location);
                    }
                }
                UnitReferenceTarget::Declaration(d) => {
                    out.declarations.entry(*d).or_default().push(location)
                }
                UnitReferenceTarget::OverloadSet(decls) => {
                    for d in decls {
                        out.declarations.entry(*d).or_default().push(location);
                    }
                }
                _ => {}
            }
        }
        for (i, call) in typed.calls().iter().enumerate() {
            out.calls.entry(call.expression()).or_default().push(i);
            if let UnitCallTarget::Declaration(d) = call.target() {
                out.ingress.entry(d).or_default().push(call.expression());
            }
        }
        for (i, row) in owned.captures().iter().enumerate() {
            out.captures.entry(row.lambda()).or_default().push(i);
        }
        for (i, row) in owned.value_deliveries().iter().enumerate() {
            out.deliveries
                .entry((row.call(), row.argument()))
                .or_default()
                .push(i);
        }
        for (i, row) in owned.drops().iter().enumerate() {
            if let UnitDropTarget::Named(s) = row.target() {
                out.named_drops.entry(s).or_default().push(i);
            }
        }
        if let Some(rows) = owned.callable_origins() {
            for (i, row) in rows.iter().enumerate() {
                out.origins.entry(row.expression()).or_default().push(i);
            }
        }
        out.formed.extend(owned.formed_owned_locals());
        out
    }

    fn call<'b>(
        &self,
        typed: &'b CompilationUnitTypes,
        id: UnitExpressionId,
    ) -> Option<&'b UnitCallDescriptor> {
        let [i] = self.calls.get(&id)?.as_slice() else {
            return None;
        };
        let row = typed.calls().get(*i)?;
        (row.expression() == id).then_some(row)
    }
}

pub(in crate::ssa) fn authenticate(
    parsed: &ParsedFile,
    facts: &SourceIndex<'_>,
    caller: DeclarationId,
    ingress: UnitExpressionId,
) -> Option<SourceAuthority> {
    let (names, typed, owned) = (facts.names, facts.typed, facts.owned);
    let index = names.names().index();
    let source = ingress.source_unit();
    let roster = index.source_units().get(source.index())?;
    let names_row = names.names().source_units().get(source.index())?;
    if roster.id() != source
        || roster.source_id() != parsed.source_id()
        || names_row.source_unit() != source
    {
        return None;
    }
    let ast = parsed.ast();
    let resolution = names_row.resolution();
    let expr = |id: ExpressionId| ast.expressions().get(id).ok();
    let qual = |id| UnitExpressionId::new(source, id);
    let reference = |id: ExpressionId| {
        let node = expr(id)?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let [row] = names.names().references_at(source, node.span()) else {
            return None;
        };
        match *row.target() {
            UnitReferenceTarget::Symbol(symbol) if symbol.source_unit() == source => Some(symbol),
            _ => None,
        }
    };
    let record = |symbol: UnitSymbolId| {
        (symbol.source_unit() == source).then_some(())?;
        let row = resolution.symbols().get(symbol.symbol().index())?;
        (row.id() == symbol.symbol() && !row.is_synthetic()).then_some(row)
    };
    let declaration = |target: DeclarationId| {
        let row = index.declarations().get(target.index())?;
        if row.id() != target || row.source_unit() != source || row.kind() != SymbolKind::Function {
            return None;
        }
        let symbol = record(names.names().declaration_symbol(target)?)?;
        if symbol.kind() != SymbolKind::Function || symbol.span() != row.name_span() {
            return None;
        }
        let scope = resolution.scopes().get(symbol.scope().index())?;
        (scope.kind() == ScopeKind::File && scope.parent().is_none()).then_some(row)
    };
    let caller_decl = declaration(caller)?;
    let caller_node = ast.items().get(caller_decl.root()).ok()?;
    let Item::Function {
        type_parameters,
        parameters: caller_parameters,
        form: caller_form,
        extension_receiver: None,
        ..
    } = caller_node.payload()
    else {
        return None;
    };
    if !type_parameters.is_empty() || !caller_parameters.is_empty() {
        return None;
    }
    let inside_caller = |span: Span| {
        let body = caller_node.span();
        body.source_id() == span.source_id()
            && body.start() <= span.start()
            && span.end() <= body.end()
    };
    let caller_body = match caller_form {
        FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(body),
            ..
        } => *body,
        _ => return None,
    };
    let Statement::Block { elements } = ast.statements().get(caller_body).ok()?.payload() else {
        return None;
    };
    let [inner, tail] = elements.as_slice() else {
        return None;
    };
    let Statement::Block {
        elements: inner_elements,
    } = ast.statements().get(*inner).ok()?.payload()
    else {
        return None;
    };
    let print = |statement: StatementId| {
        let Statement::Expression { expression } = ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let call = facts.call(typed, qual(*expression))?;
        if !call.prints_line()
            || call.aborts()
            || owned.call_may_dispatch(qual(*expression)) != Some(true)
        {
            return None;
        }
        let Expression::Call { arguments, .. } = expr(*expression)?.payload() else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let Expression::String { parts } = expr(arg.value)?.payload() else {
            return None;
        };
        Some((qual(*expression), parts.as_slice()))
    };
    let (tail_call, tail_parts) = print(*tail)?;
    if !matches!(tail_parts, [StringPart::Text(_)]) {
        return None;
    }
    let call = facts.call(typed, ingress)?;
    let UnitCallTarget::Declaration(target) = call.target() else {
        return None;
    };
    if target == caller
        || call.aborts()
        || call.receiver().is_some()
        || call.result_source() != CallableResultSource::Owned
        || owned.call_may_dispatch(ingress) != Some(true)
        || !inside_caller(expr(ingress.expression())?.span())
    {
        return None;
    }
    let target_decl = declaration(target)?;
    let signature = unit_callable_signature(typed, UnitCallableTarget::Declaration(target))?;
    let [formal] = signature.parameters() else {
        return None;
    };
    let [type_parameter] = signature.type_parameters() else {
        return None;
    };
    let formal_symbol = formal.symbol()?;
    if signature.receiver().is_some()
        || formal.mode() != ParameterMode::Value
        || formal.ty() != signature.return_type()
        || !matches!(typed.types().get(formal.ty()), Some(UnitTypeKind::TypeParameter(t)) if t == type_parameter)
        || record(formal_symbol)?.kind() != SymbolKind::ValueParameter
        || owned.binding_kind(formal_symbol) != Some(OwnershipBindingKind::Owned)
    {
        return None;
    }
    let Item::Function {
        form,
        type_parameters,
        parameters,
        extension_receiver: None,
        ..
    } = ast.items().get(target_decl.root()).ok()?.payload()
    else {
        return None;
    };
    if !matches!(type_parameters.as_slice(), [p] if p.bound.is_none()) || parameters.len() != 1 {
        return None;
    }
    let [syntax_formal] = parameters.as_slice() else {
        return None;
    };
    let NameMarker::Present(formal_marker) = syntax_formal.name else {
        return None;
    };
    if !matches!(syntax_formal.mode_marker, Some(ParameterModeMarker::Own(_)))
        || formal.span() != syntax_formal.span
        || record(formal_symbol)?.span() != formal_marker
    {
        return None;
    }
    let FunctionForm::Explicit { body, .. } = form else {
        return None;
    };
    let (result, return_site) = match *body {
        FunctionBody::Expression { expression, .. } => (expression, expression),
        FunctionBody::Block(block) => {
            let Statement::Block { elements } = ast.statements().get(block).ok()?.payload() else {
                return None;
            };
            let [stmt] = elements.as_slice() else {
                return None;
            };
            let Statement::Expression { expression } = ast.statements().get(*stmt).ok()?.payload()
            else {
                return None;
            };
            let Expression::Return {
                value: Some(value), ..
            } = expr(*expression)?.payload()
            else {
                return None;
            };
            (*value, *expression)
        }
        FunctionBody::Absent => return None,
    };
    if reference(result) != Some(formal_symbol)
        || typed.expression_type(qual(result)) != Some(formal.ty())
    {
        return None;
    }
    let [concrete] = call.instance().type_arguments() else {
        return None;
    };
    let int = typed.types().builtin(BuiltinType::Int)?;
    if !matches!(typed.types().get(*concrete), Some(UnitTypeKind::Function { move_only: true, parameters, return_type }) if parameters.is_empty() && *return_type == int)
        || call.return_type() != *concrete
    {
        return None;
    }
    let [mapping] = call.arguments() else {
        return None;
    };
    if (
        mapping.argument_index(),
        mapping.parameter_index(),
        mapping.mode(),
    ) != (0, 0, ParameterMode::Value)
        || mapping.crosses_thread()
        || mapping.parameter_type() != *concrete
    {
        return None;
    }
    let Expression::Call {
        callee,
        type_arguments,
        arguments,
        ..
    } = expr(ingress.expression())?.payload()
    else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    if !matches!(expr(*callee)?.payload(), Expression::Name)
        || argument.mode_marker.is_some()
        || argument.named_prefix.is_some()
    {
        return None;
    }
    let callee_span = expr(*callee)?.span();
    let [callee_ref] = names.names().references_at(source, callee_span) else {
        return None;
    };
    let target_symbol = names.names().declaration_symbol(target)?;
    if !matches!(callee_ref.target(), UnitReferenceTarget::Declaration(d) if *d==target)
        && !matches!(callee_ref.target(), UnitReferenceTarget::Symbol(s) if *s==target_symbol)
    {
        return None;
    }
    if facts.ingress.get(&target)?.as_slice() != [ingress] {
        return None;
    }
    let location = (source, callee_span);
    let declared = facts.declarations.get(&target);
    let symbolic = facts.references.get(&target_symbol);
    if declared.is_none() && symbolic.is_none()
        || [declared, symbolic]
            .into_iter()
            .flatten()
            .any(|rows| rows.as_slice() != [location])
    {
        return None;
    }
    if typed.expression_type(ingress) != Some(*concrete) {
        return None;
    }
    let operand = qual(argument.value);
    if typed.expression_type(operand) != Some(*concrete) || !owned.call_argument_completed(operand)
    {
        return None;
    }
    let [origin] = facts.origins.get(&operand)?.as_slice() else {
        return None;
    };
    let UnitCallableOrigin::Lambda(formation) = owned.callable_origins()?.get(*origin)?.origin()
    else {
        return None;
    };
    if formation.source_unit() != source
        || !inside_caller(expr(formation.expression())?.span())
        || typed.expression_type(formation) != Some(*concrete)
    {
        return None;
    }
    let Expression::Lambda {
        move_span: Some(_),
        parameters,
        body: lambda_body,
        ..
    } = expr(formation.expression())?.payload()
    else {
        return None;
    };
    if !parameters.is_empty() {
        return None;
    }
    let Statement::LambdaBody { elements } = ast.statements().get(*lambda_body).ok()?.payload()
    else {
        return None;
    };
    let [lambda_stmt] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression: member } =
        ast.statements().get(*lambda_stmt).ok()?.payload()
    else {
        return None;
    };
    let Expression::Member {
        receiver: root,
        safe: false,
        ..
    } = expr(*member)?.payload()
    else {
        return None;
    };
    if typed.expression_type(qual(*member)) != Some(int) {
        return None;
    }
    let field = typed.aggregate_projection(qual(*member))?;
    if field.expression() != qual(*member)
        || field.receiver() != UnitAggregateProjectionReceiver::Expression(qual(*root))
        || field.kind() != UnitAggregateProjectionKind::Field
        || field.ty() != int
        || record(field.field())?.kind() != SymbolKind::Field
    {
        return None;
    }
    // Ordinary member resolution is a typed aggregate projection, not a
    // bare lexical name fact; authenticate that exact source-qualified row.
    let [capture_index] = facts.captures.get(&formation)?.as_slice() else {
        return None;
    };
    let capture = owned.captures().get(*capture_index)?;
    let UnitClosureCaptureSource::Symbol(captured) = capture.source() else {
        return None;
    };
    if capture.mode() != ClosureCaptureMode::Owned
        || capture.effect() != ClosureCaptureEffect::Move
        || capture.borrow_kind().is_some()
        || record(captured)?.kind() != SymbolKind::Variable
        || typed.symbol_type(captured) != Some(capture.ty())
        || typed.is_resource_type(capture.ty()) != Some(true)
        || !facts.formed.contains(&captured)
        || reference(*root) != Some(captured)
        || capture.reference_span() != expr(*root)?.span()
    {
        return None;
    }
    let local = |stmt: StatementId, explicit_type: bool| {
        let Statement::LocalVariable { declaration } = ast.statements().get(stmt).ok()?.payload()
        else {
            return None;
        };
        let node = ast.items().get(*declaration).ok()?;
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(marker),
            type_ref,
            initializer,
            ..
        } = node.payload()
        else {
            return None;
        };
        if explicit_type && type_ref.is_none() {
            return None;
        }
        let [symbol] = facts.binders.get(&(source, *marker))?.as_slice() else {
            return None;
        };
        let row = record(*symbol)?;
        if row.kind() != SymbolKind::Variable || row.span() != *marker {
            return None;
        }
        Some((*symbol, qual(*initializer)))
    };
    let [resource_stmt, middle @ .., holder_stmt, print_stmt] = inner_elements.as_slice() else {
        return None;
    };
    let (actual_capture, construction) = local(*resource_stmt, false)?;
    let ctor = typed.construction(construction)?;
    let UnitConstructionTarget::Nominal(nominal) = ctor.target() else {
        return None;
    };
    if actual_capture != captured
        || ctor.result_type() != capture.ty()
        || index.declarations().get(nominal.index())?.source_unit() != source
    {
        return None;
    }
    let nominal = typed.signatures().declaration(nominal)?.nominal()?;
    if !nominal
        .fields()
        .iter()
        .any(|row| row.symbol() == field.field() && row.ty() == int)
    {
        return None;
    }
    let [delivery_index] = facts.deliveries.get(&(ingress, operand))?.as_slice() else {
        return None;
    };
    let delivery = owned.value_deliveries().get(*delivery_index)?;
    if delivery.parameter_span() != Some(formal.span()) {
        return None;
    }
    let prior = if operand == formation && type_arguments.len() == 1 && middle.is_empty() {
        if delivery.kind() != UnitValueDeliveryKind::Temporary
            || delivery.source() != &UnitValueDeliverySource::Temporary(operand)
        {
            return None;
        }
        None
    } else if operand != formation && type_arguments.is_empty() {
        let [payload_stmt] = middle else {
            return None;
        };
        let (symbol, initializer) = local(*payload_stmt, true)?;
        if initializer != formation
            || typed.symbol_type(symbol) != Some(*concrete)
            || !facts.formed.contains(&symbol)
        {
            return None;
        }
        if reference(argument.value) != Some(symbol)
            || delivery.kind() != UnitValueDeliveryKind::Move
            || !delivery
                .place()
                .is_some_and(|p| p.is_root() && p.root() == symbol)
        {
            return None;
        }
        Some(symbol)
    } else {
        return None;
    };
    let (holder, initializer) = local(*holder_stmt, true)?;
    if initializer != ingress
        || typed.symbol_type(holder) != Some(*concrete)
        || prior == Some(holder)
        || !facts.formed.contains(&holder)
    {
        return None;
    }
    let (print_call, parts) = print(*print_stmt)?;
    let [
        StringPart::Interpolation {
            expression: first, ..
        },
        StringPart::Text(_),
        StringPart::Interpolation {
            expression: second, ..
        },
    ] = parts
    else {
        return None;
    };
    let read = |id: ExpressionId| {
        let call = facts.call(typed, qual(id))?;
        let Expression::Call {
            callee, arguments, ..
        } = expr(id)?.payload()
        else {
            return None;
        };
        if call.target() != UnitCallTarget::FunctionValue
            || !arguments.is_empty()
            || !call.arguments().is_empty()
            || call.return_type() != int
            || call.aborts()
            || owned.call_may_dispatch(qual(id)) != Some(true)
            || reference(*callee) != Some(holder)
        {
            return None;
        }
        Some((qual(id), expr(*callee)?.span()))
    };
    let first = read(*first)?;
    let second = read(*second)?;
    if first.0 == second.0 || first.1.start() >= second.1.start() {
        return None;
    }
    let refs = facts.references.get(&holder)?;
    if refs.len() != 2 || !refs.contains(&(source, first.1)) || !refs.contains(&(source, second.1))
    {
        return None;
    }
    if facts.named_drops.contains_key(&formal_symbol)
        || facts.named_drops.contains_key(&captured)
        || prior.is_some_and(|s| facts.named_drops.contains_key(&s))
    {
        return None;
    }
    let [drop_index] = facts.named_drops.get(&holder)?.as_slice() else {
        return None;
    };
    let drop = owned.drops().get(*drop_index)?;
    if drop.is_conditional_temporary() || drop.value_origin() != record(holder)?.span() {
        return None;
    }
    // The captured resource has observable destruction. The holder stays
    // live until its actual enclosing lexical block exits, not its final read.
    if drop.point() != UnitDropPoint::AfterStatement(UnitStatementId::new(source, *inner)) {
        return None;
    }
    Some(SourceAuthority {
        declaration: target,
        formal: formal_symbol,
        returned_formal: qual(result),
        return_site: qual(return_site),
        concrete: *concrete,
        ingress,
        operand,
        formation,
        captured,
        constructor: construction,
        capture_reference: qual(*root),
        member_read: qual(*member),
        projected_field: field.field(),
        print_call,
        tail_call,
        lexical_scope: UnitStatementId::new(source, *inner),
        prior,
        holder,
        reads: [first.0, second.0],
        drop: *drop,
    })
}
