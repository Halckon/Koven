//! Exact source nomination for the bounded ordinary synchronous writer-wrapper.
//! Candidate identity is derived from real name/type/ownership products, before
//! any SSA operands exist. Construct one index for the compilation unit.
use super::*;

#[cfg(test)]
mod actual_wrapper;
#[cfg(test)]
mod actual_writer_baseline;
pub(in crate::ssa) mod physical_certificate;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, OwnedCompilationUnitView,
        UnitCallableOrigin, UnitClosureCaptureDescriptor, UnitClosureCaptureSource,
    },
    parser::{
        AssignmentOperator, Expression, FunctionBody, FunctionForm, LiteralKind, Statement,
        StringPart, VariableKind,
    },
    source::SourceId,
    type_checking::{BuiltinType, CallableResultSource, ParameterMode},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct SourcePlan {
    lexical: DeclarationId,
    host_span: Span,
    source_unit: SourceUnitId,
    root: UnitSymbolId,
    root_initializer: UnitExpressionId,
    root_span: Span,
    root_statement_span: Span,
    root_initializer_span: Span,
    root_initializer_literal: i128,
    writer_symbol: UnitSymbolId,
    writer_binding_span: Span,
    writer: UnitExpressionId,
    writer_span: Span,
    writer_assignment: UnitExpressionId,
    writer_assignment_span: Span,
    writer_assignment_target: UnitExpressionId,
    writer_assignment_target_span: Span,
    writer_assignment_value: UnitExpressionId,
    writer_assignment_value_span: Span,
    writer_assignment_literal: i128,
    writer_assignment_operator: AssignmentOperator,
    writer_print: Option<SourcePrint>,
    wrapper_symbol: UnitSymbolId,
    wrapper_binding_span: Span,
    wrapper: UnitExpressionId,
    wrapper_span: Span,
    ingress: UnitExpressionId,
    ingress_span: Span,
    calls: Vec<(UnitExpressionId, Span)>,
    call_refs: Vec<Span>,
}

impl SourcePlan {
    pub(in crate::ssa) fn lexical(&self) -> DeclarationId {
        self.lexical
    }
    pub(in crate::ssa) fn source_unit(&self) -> SourceUnitId {
        self.source_unit
    }
    pub(in crate::ssa) fn root(&self) -> UnitSymbolId {
        self.root
    }
    pub(in crate::ssa) fn writer_symbol(&self) -> UnitSymbolId {
        self.writer_symbol
    }
    pub(in crate::ssa) fn writer(&self) -> UnitExpressionId {
        self.writer
    }
    pub(in crate::ssa) fn writer_span(&self) -> Span {
        self.writer_span
    }
    pub(in crate::ssa) fn wrapper(&self) -> UnitExpressionId {
        self.wrapper
    }
    pub(in crate::ssa) fn wrapper_span(&self) -> Span {
        self.wrapper_span
    }

    /// Re-check the frozen semantic identity envelope against the same sealed
    /// products before planning the physical route. Every stored source ID
    /// remains authoritative; the SSA receipt will carry only spans/literals.
    fn coherent(&self, index: &Index<'_, '_, '_>) -> Option<()> {
        let view = index.view;
        let names = view.names().names();
        let typed = view.types();
        let owned = view.ownership();
        let int = typed.types().builtin(BuiltinType::Int)?;
        let unit = typed.types().builtin(BuiltinType::Unit)?;
        let declaration = names.index().declarations().get(self.lexical.index())?;
        if !view.has_final_type_receipt()
            || declaration.id() != self.lexical
            || declaration.source_unit() != self.source_unit
        {
            return None;
        }
        let resolution = names
            .source_units()
            .get(self.source_unit.index())?
            .resolution();
        let bindings = [
            (self.root, self.root_span),
            (self.writer_symbol, self.writer_binding_span),
            (self.wrapper_symbol, self.wrapper_binding_span),
        ];
        let mut distinct_symbols = BTreeSet::new();
        for (symbol, span) in bindings {
            if symbol.source_unit() != self.source_unit
                || !distinct_symbols.insert(symbol)
                || resolution.symbols().get(symbol.symbol().index())?.span() != span
            {
                return None;
            }
        }
        if typed.symbol_type(self.root) != Some(int)
            || typed.expression_type(self.root_initializer) != Some(int)
            || typed.symbol_type(self.writer_symbol) != typed.expression_type(self.writer)
            || typed.symbol_type(self.wrapper_symbol) != typed.expression_type(self.wrapper)
        {
            return None;
        }
        let assignment = typed.assignment(self.writer_assignment)?;
        if assignment.expression() != self.writer_assignment
            || assignment.target() != self.writer_assignment_target
            || assignment.value() != self.writer_assignment_value
            || assignment.target_type() != int
            || assignment.operator() != self.writer_assignment_operator
            || !assignment.falls_through()
            || typed.expression_type(self.writer_assignment_value) != Some(int)
        {
            return None;
        }
        let roster = names.index().source_units().get(self.source_unit.index())?;
        let parsed = *index.parsed.get(&roster.source_id())?;
        let expression_span = |id: UnitExpressionId, span: Span| {
            id.source_unit() == self.source_unit
                && parsed
                    .ast()
                    .expressions()
                    .get(id.expression())
                    .ok()
                    .is_some_and(|node| node.span() == span)
        };
        let mut expressions = Vec::new();
        for (id, span) in [
            (self.root_initializer, self.root_initializer_span),
            (self.writer, self.writer_span),
            (self.writer_assignment, self.writer_assignment_span),
            (
                self.writer_assignment_target,
                self.writer_assignment_target_span,
            ),
            (
                self.writer_assignment_value,
                self.writer_assignment_value_span,
            ),
            (self.wrapper, self.wrapper_span),
            (self.ingress, self.ingress_span),
        ]
        .into_iter()
        .chain(self.calls.iter().copied())
        {
            if !expression_span(id, span) {
                return None;
            }
            expressions.push(id);
        }
        for call_id in std::iter::once(self.ingress).chain(self.calls.iter().map(|(id, _)| *id)) {
            let call = typed.call(call_id)?;
            if call.expression() != call_id
                || call.target() != UnitCallTarget::FunctionValue
                || !call.arguments().is_empty()
                || call.receiver().is_some()
                || call.return_type() != unit
                || call.result_source() != CallableResultSource::Owned
                || call.aborts()
                || owned.call_may_dispatch(call_id) != Some(true)
            {
                return None;
            }
        }
        if let Some(print) = &self.writer_print {
            let string = typed.types().builtin(BuiltinType::String)?;
            if !expression_span(print.call, print.span)
                || !expression_span(print.argument, print.argument_span)
                || !expression_span(print.interpolation, print.interpolation_span)
            {
                return None;
            }
            let call = typed.call(print.call)?;
            let [delivery] = call.arguments() else {
                return None;
            };
            let [reference] = names.references_at(self.source_unit, print.interpolation_span)
            else {
                return None;
            };
            if call.expression() != print.call
                || call.target() != print.target
                || !matches!(print.target, UnitCallTarget::External(_))
                || !call.prints_line()
                || call.receiver().is_some()
                || call.aborts()
                || call.return_type() != unit
                || call.result_source() != CallableResultSource::Owned
                || delivery.argument_index() != 0
                || delivery.parameter_index() != 0
                || delivery.mode() != ParameterMode::Borrow
                || delivery.parameter_type() != string
                || delivery.crosses_thread()
                || owned.call_may_dispatch(print.call) != Some(true)
                || typed.expression_type(print.argument) != Some(string)
                || *reference.target() != UnitReferenceTarget::Symbol(self.root)
            {
                return None;
            }
            expressions.extend([print.call, print.argument, print.interpolation]);
        }
        let mut distinct_expressions = BTreeSet::new();
        expressions
            .into_iter()
            .all(|id| id.source_unit() == self.source_unit && distinct_expressions.insert(id))
            .then_some(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SourcePrint {
    call: UnitExpressionId,
    target: UnitCallTarget,
    argument: UnitExpressionId,
    interpolation: UnitExpressionId,
    argument_span: Span,
    interpolation_span: Span,
    span: Span,
}

struct Index<'a, 'v, 'p: 'v> {
    view: &'a OwnedCompilationUnitView<'v, 'p>,
    parsed: std::collections::HashMap<SourceId, &'p ParsedFile>,
    captures: BTreeMap<UnitExpressionId, Vec<&'v UnitClosureCaptureDescriptor>>,
    refs: BTreeMap<UnitSymbolId, Vec<Span>>,
}

impl<'a, 'v, 'p: 'v> Index<'a, 'v, 'p> {
    fn new(view: &'a OwnedCompilationUnitView<'v, 'p>) -> Option<Self> {
        if !view.has_final_type_receipt() {
            return None;
        }
        let names = view.names();
        let owned = view.ownership();
        let mut parsed = std::collections::HashMap::new();
        for input in view.inputs() {
            if parsed.insert(input.source_id(), input.parsed()).is_some() {
                return None;
            }
        }
        let mut this = Self {
            view,
            parsed,
            captures: BTreeMap::new(),
            refs: BTreeMap::new(),
        };
        for capture in owned.captures() {
            this.captures
                .entry(capture.lambda())
                .or_default()
                .push(capture);
        }
        for row in names.names().references() {
            if let UnitReferenceTarget::Symbol(symbol) = row.target() {
                this.refs.entry(*symbol).or_default().push(row.span());
            }
        }
        Some(this)
    }

    fn unique_capture(
        &self,
        lambda: UnitExpressionId,
        permission: LoanKind,
    ) -> Option<(UnitSymbolId, UnitTypeId, Span)> {
        let [capture] = self.captures.get(&lambda)?.as_slice() else {
            return None;
        };
        if capture.mode() != ClosureCaptureMode::Shared
            || capture.effect() != ClosureCaptureEffect::Borrow
            || capture.borrow_kind() != Some(permission)
        {
            return None;
        }
        let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
            return None;
        };
        Some((symbol, capture.ty(), capture.reference_span()))
    }

    fn exact_refs(&self, symbol: UnitSymbolId, expected: &[Span]) -> bool {
        // Existing references are source-order indexed; the caller supplies AST order.
        self.refs.get(&symbol).is_some_and(|refs| refs == expected)
    }
}

fn nominate(index: &Index<'_, '_, '_>, lexical: DeclarationId) -> Result<SourcePlan, &'static str> {
    let mut first_gate = "source declaration";
    let plan = nominate_inner(index, lexical, &mut first_gate);
    plan.ok_or(first_gate)
}

fn nominate_inner(
    index: &Index<'_, '_, '_>,
    lexical: DeclarationId,
    gate: &mut &'static str,
) -> Option<SourcePlan> {
    let names = index.view.names();
    let typed = index.view.types();
    let owned: &dyn UnitLoweringFacts = index.view.ownership();

    let declaration = names.names().index().declarations().get(lexical.index())?;
    let source_unit = declaration.source_unit();
    let roster = names
        .names()
        .index()
        .source_units()
        .get(source_unit.index())?;
    let parsed = *index.parsed.get(&roster.source_id())?;
    let resolution = names
        .names()
        .source_units()
        .get(source_unit.index())?
        .resolution();
    let ast = parsed.ast();
    let exprs = ast.expressions();
    let stmts = ast.statements();
    let item = ast.items().get(declaration.root()).ok()?;
    let scope = item.span();
    if scope.source_id() != roster.source_id() {
        return None;
    }
    *gate = "host source block form";
    let Item::Function {
        form:
            FunctionForm::ImplicitUnitBlock(body)
            | FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                result_source: None,
                ..
            },
        ..
    } = item.payload()
    else {
        return None;
    };
    // Both source forms have exactly the same checked owned Unit signature; no
    // Absent/expression body or carrier/borrow result enters this nomination.
    *gate = "host checked owned Unit signature";
    let signature = typed.signatures().declaration(lexical)?.callable()?;
    let unit = typed.types().builtin(BuiltinType::Unit)?;
    let int = typed.types().builtin(BuiltinType::Int)?;
    if signature.target() != UnitCallableTarget::Declaration(lexical)
        || !signature.has_body()
        || !signature.type_parameters().is_empty()
        || signature.extension_receiver_symbol().is_some()
        || signature.receiver().is_some()
        || signature.result_source() != CallableResultSource::Owned
        || !signature.parameters().is_empty()
        || signature.return_type() != unit
    {
        return None;
    }
    *gate = "host block payload";
    let Statement::Block { elements } = stmts.get(*body).ok()?.payload() else {
        return None;
    };
    *gate = "host four statements";
    let [root_stmt, writer_stmt, wrapper_stmt, invoke_stmt] = elements.as_slice() else {
        return None;
    };
    let variable = |statement: StatementId| {
        let Statement::LocalVariable { declaration } = stmts.get(statement).ok()?.payload() else {
            return None;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        Some((*kind, *name, *initializer))
    };
    let expression = |statement: StatementId| {
        let Statement::Expression { expression } = stmts.get(statement).ok()?.payload() else {
            return None;
        };
        Some(*expression)
    };
    let id = |expression| UnitExpressionId::new(source_unit, expression);
    let span = |expression| Some(exprs.get(expression).ok()?.span());
    let binding = |symbol: UnitSymbolId, expected: Span| {
        symbol.source_unit() == source_unit
            && resolution
                .symbols()
                .get(symbol.symbol().index())
                .is_some_and(|s| s.span() == expected)
    };
    let reference = |expression: ExpressionId| {
        let node = exprs.get(expression).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let [reference] = names.names().references_at(source_unit, node.span()) else {
            return None;
        };
        let UnitReferenceTarget::Symbol(symbol) = *reference.target() else {
            return None;
        };
        (symbol.source_unit() == source_unit).then_some(symbol)
    };
    let is_int = |expression| {
        matches!(
            exprs.get(expression).ok().map(|node| node.payload()),
            Some(Expression::Literal(LiteralKind::Integer(_)))
        ) && typed.expression_type(id(expression)) == Some(int)
    };
    let function_unit = |expression| {
        let ty = typed.expression_type(id(expression))?;
        match typed.types().get(ty)? {
            UnitTypeKind::Function {
                move_only: false,
                parameters,
                return_type,
            } if parameters.is_empty() && *return_type == unit => Some(()),
            _ => None,
        }
    };
    *gate = "root local declaration";
    let (VariableKind::Var, root_name, initial) = variable(*root_stmt)? else {
        return None;
    };
    *gate = "root initializer exact Int literal";
    if !is_int(initial) {
        return None;
    }
    *gate = "writer immutable local declaration";
    let (VariableKind::Val, writer_name, writer) = variable(*writer_stmt)? else {
        return None;
    };
    *gate = "wrapper immutable local declaration";
    let (VariableKind::Val, wrapper_name, wrapper) = variable(*wrapper_stmt)? else {
        return None;
    };
    let writer_id = id(writer);
    let wrapper_id = id(wrapper);
    *gate = "writer unique exclusive capture";
    let (root, root_capture, root_first) = index.unique_capture(writer_id, LoanKind::Exclusive)?;
    *gate = "wrapper unique shared capture";
    let (writer_symbol, writer_capture, writer_first) =
        index.unique_capture(wrapper_id, LoanKind::Shared)?;
    *gate = "capture source/typed root/non-move";
    if !binding(root, root_name)
        || !binding(writer_symbol, writer_name)
        || typed.symbol_type(root) != Some(int)
        || root_capture != int
        || owned.closure(writer_id)?.move_owned()
        || owned.closure(wrapper_id)?.move_owned()
    {
        return None;
    }
    *gate = "writer zero-argument Unit type";
    function_unit(writer)?;
    *gate = "wrapper zero-argument Unit type";
    function_unit(wrapper)?;
    *gate = "writer captured binding type identity";
    if typed.symbol_type(writer_symbol) != Some(writer_capture)
        || typed.symbol_type(writer_symbol) != typed.expression_type(writer_id)
    {
        return None;
    }
    // Exact non-move, zero-argument literal formation with an actual entered body.
    let lambda = |expression| {
        let Expression::Lambda {
            move_span: None,
            parameters,
            body,
            ..
        } = exprs.get(expression).ok()?.payload()
        else {
            return None;
        };
        if !parameters.is_empty() || !owned.lambda_was_entered(id(expression)) {
            return None;
        }
        let Statement::LambdaBody { elements } = stmts.get(*body).ok()?.payload() else {
            return None;
        };
        Some(elements)
    };
    *gate = "writer entered non-move lambda body";
    let writer_elements = lambda(writer)?;
    *gate = "writer body statement count";
    let (assignment, print) = match writer_elements.as_slice() {
        [assignment] => (expression(*assignment)?, None),
        [assignment, print] => (expression(*assignment)?, Some(expression(*print)?)),
        _ => return None,
    };
    *gate = "writer assignment AST";
    let Expression::Assignment {
        target,
        operator,
        value,
        ..
    } = exprs.get(assignment).ok()?.payload()
    else {
        return None;
    };
    if !matches!(
        operator,
        AssignmentOperator::Assign | AssignmentOperator::AddAssign
    ) || reference(*target) != Some(root)
        || !is_int(*value)
    {
        return None;
    }
    *gate = "writer typed assignment";
    let assigned = typed.assignment(id(assignment))?;
    if assigned.expression() != id(assignment)
        || assigned.target() != id(*target)
        || assigned.value() != id(*value)
        || assigned.operator() != *operator
        || assigned.target_type() != int
        || !assigned.falls_through()
    {
        return None;
    }
    *gate = "root first reference identity";
    let mut root_refs = vec![span(*target)?];
    if root_first != root_refs[0] {
        return None;
    }
    let print_receipt = if let Some(print) = print {
        *gate = "writer intrinsic print typed delivery";
        let descriptor = typed.call(id(print))?;
        let string = typed.types().builtin(BuiltinType::String)?;
        let [delivery] = descriptor.arguments() else {
            return None;
        };
        if !descriptor.prints_line()
            || !matches!(descriptor.target(), UnitCallTarget::External(_))
            || descriptor.expression() != id(print)
            || descriptor.receiver().is_some()
            || descriptor.result_source() != CallableResultSource::Owned
            || descriptor.return_type() != unit
            || !descriptor.instance().type_arguments().is_empty()
            || delivery.argument_index() != 0
            || delivery.parameter_index() != 0
            || delivery.mode() != ParameterMode::Borrow
            || delivery.parameter_type() != string
            || delivery.crosses_thread()
            || descriptor.aborts()
            || owned.call_may_dispatch(id(print)) != Some(true)
        {
            return None;
        }
        *gate = "writer print interpolation AST and reference";
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = exprs.get(print).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty()
            || argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
            || typed.expression_type(id(argument.value)) != Some(string)
        {
            return None;
        }
        let Expression::String { parts } = exprs.get(argument.value).ok()?.payload() else {
            return None;
        };
        let [StringPart::Interpolation { expression, .. }] = parts.as_slice() else {
            return None;
        };
        if reference(*expression) != Some(root) {
            return None;
        }
        root_refs.push(span(*expression)?);
        Some(SourcePrint {
            call: id(print),
            target: descriptor.target(),
            argument: id(argument.value),
            interpolation: id(*expression),
            argument_span: span(argument.value)?,
            interpolation_span: span(*expression)?,
            span: span(print)?,
        })
    } else {
        None
    };
    *gate = "root exact reference inventory";
    if !index.exact_refs(root, &root_refs) {
        return None;
    }
    let callable = |expression: ExpressionId,
                    formation: UnitExpressionId,
                    gate: &mut &'static str| {
        *gate = "invocation call AST";
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = exprs.get(expression).ok()?.payload()
        else {
            return None;
        };
        *gate = "invocation typed function-value descriptor";
        let desc = typed.call(id(expression))?;
        if !arguments.is_empty()
            || !type_arguments.is_empty()
            || desc.target() != UnitCallTarget::FunctionValue
            || desc.expression() != id(expression)
            || !desc.arguments().is_empty()
            || !desc.instance().type_arguments().is_empty()
            || desc.receiver().is_some()
            || desc.result_source() != CallableResultSource::Owned
            || desc.return_type() != unit
            || desc.aborts()
        {
            return None;
        }
        *gate = "invocation actual dispatch fact";
        if owned.call_may_dispatch(id(expression)) != Some(true) {
            return None;
        }
        *gate = "invocation actual callable origin";
        if owned.callable_origin(id(*callee))?.origin() != UnitCallableOrigin::Lambda(formation) {
            return None;
        }
        *gate = "invocation exact source reference";
        Some((reference(*callee)?, span(*callee)?))
    };
    *gate = "wrapper entered non-move lambda body";
    let wrapper_elements = lambda(wrapper)?;
    *gate = "wrapper one or two invocations";
    if !(1..=2).contains(&wrapper_elements.len()) {
        return None;
    }
    let mut calls = Vec::new();
    let mut writer_refs = Vec::new();
    for statement in wrapper_elements {
        *gate = "wrapper body expression statement";
        let call = expression(*statement)?;
        let (callee, use_span) = callable(call, writer_id, gate)?;
        *gate = "wrapper invocation source symbol";
        if callee != writer_symbol {
            return None;
        }
        calls.push((id(call), span(call)?));
        writer_refs.push(use_span);
    }
    *gate = "host direct invocation statement";
    let ingress = expression(*invoke_stmt)?;
    let (wrapper_symbol, wrapper_ref) = callable(ingress, wrapper_id, gate)?;
    *gate = "writer/wrapper exact reference inventory";
    if !binding(wrapper_symbol, wrapper_name)
        || typed.symbol_type(wrapper_symbol) != typed.expression_type(wrapper_id)
        || writer_refs.first() != Some(&writer_first)
        || wrapper_symbol == writer_symbol
        || !index.exact_refs(writer_symbol, &writer_refs)
        || !index.exact_refs(wrapper_symbol, &[wrapper_ref])
    {
        return None;
    }
    *gate = "source-qualified frozen spans";
    let literal = |expression: ExpressionId| {
        let node = exprs.get(expression).ok()?;
        let Expression::Literal(LiteralKind::Integer(kind)) = node.payload() else {
            return None;
        };
        lang_frontend::type_checking::integer_literal_magnitude(
            index.view.sources().slice(node.span()).ok()?,
            *kind,
        )
        .and_then(|value| i128::try_from(value).ok())
    };
    Some(SourcePlan {
        lexical,
        host_span: scope,
        source_unit,
        root,
        root_initializer: id(initial),
        root_span: root_name,
        root_statement_span: stmts.get(*root_stmt).ok()?.span(),
        root_initializer_span: span(initial)?,
        root_initializer_literal: literal(initial)?,
        writer_symbol,
        writer_binding_span: writer_name,
        writer: writer_id,
        writer_span: span(writer)?,
        writer_assignment: id(assignment),
        writer_assignment_span: span(assignment)?,
        writer_assignment_target: id(*target),
        writer_assignment_target_span: span(*target)?,
        writer_assignment_value: id(*value),
        writer_assignment_value_span: span(*value)?,
        writer_assignment_literal: literal(*value)?,
        writer_assignment_operator: *operator,
        writer_print: print_receipt,
        wrapper_symbol,
        wrapper_binding_span: wrapper_name,
        wrapper: wrapper_id,
        wrapper_span: span(wrapper)?,
        ingress: id(ingress),
        ingress_span: span(ingress)?,
        calls,
        call_refs: writer_refs,
    })
}

/// Ordinary, singleton, same-analysis source plan. The two real physical tapes
/// that passed private verification are deliberately the only nominated production shapes.
pub(in crate::ssa) fn prepare(
    view: &OwnedCompilationUnitView<'_, '_>,
    entry: DeclarationId,
) -> Result<Option<UnitInstancePlan>, LoweringError> {
    if !view.has_final_type_receipt()
        || !view
            .ownership()
            .captures()
            .iter()
            .any(|row| row.borrow_kind() == Some(LoanKind::Exclusive))
    {
        return Ok(None);
    }
    let Some(index) = Index::new(view) else {
        return Ok(None);
    };
    let Ok(plan) = nominate(&index, entry) else {
        return Ok(None);
    };
    plan.coherent(&index).ok_or(LoweringError {
        kind: LoweringErrorKind::InvalidModel,
        span: Some(plan.host_span),
    })?;

    if !matches!(
        (plan.writer_assignment_operator, &plan.writer_print),
        (AssignmentOperator::Assign, None) | (AssignmentOperator::AddAssign, Some(_))
    ) {
        return Ok(None);
    }
    let parsed = parsed_by_source_unit(view.inputs(), view.names())?;
    let mut instances = plan_unit_instances_from_facts(
        &parsed,
        view.names(),
        view.types(),
        view.ownership(),
        entry,
        MAX_UNIT_GENERIC_INSTANCES,
    )?;
    if instances.callables.narrow_writer.replace(plan).is_some() {
        return Err(LoweringError {
            kind: LoweringErrorKind::InvalidModel,
            span: None,
        });
    }
    Ok(Some(instances))
}

#[test]
fn source_nomination_uses_real_ordinary_names_types_captures_and_call_sites() {
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::{OwnedCompilationUnitViewError, owned_compilation_unit_view},
        source::SourceMap,
        type_checking::{complete_compilation_unit_types, standard_environments},
    };
    for rooted in [false, true] {
        for (text, rejected) in [
            (
                "fun main() { var n = 0; val w = { n = 1 }; val x = { w() }; x() }",
                None,
            ),
            (
                "fun main(): Unit { var n = 0; val w = { n = 1 }; val x = { w() }; x() }",
                None,
            ),
            (
                r#"fun main() { var n = 0; val w = { n += 1; println("${n}") }; val x = { w(); w() }; x() }"#,
                None,
            ),
            (
                r#"fun main(): Unit { var n = 0; val w = { n += 1; println("${n}") }; val x = { w(); w() }; x() }"#,
                None,
            ),
            (
                "fun main() { var n = 0; val w = { n = 1 }; val x = { w(); w(); w() }; x() }",
                Some("wrapper one or two invocations"),
            ),
            (
                "fun main() { var n = 0; val w = { n = 1 }; val x = { w() }; x(); x() }",
                Some("host four statements"),
            ),
        ] {
            let mut sources = SourceMap::new();
            let (source, file) = parsed(&mut sources, "wrapper.ko", text);
            let (foreign_source, foreign_file) = parsed(&mut sources, "foreign.ko", text);
            let inputs = [if rooted {
                SourceUnitInput::new("root", "wrapper.ko", source, &file)
            } else {
                SourceUnitInput::memory_document(source, &file)
            }];
            let (env, types) = standard_environments();
            let (names, typed, checked) = analyze(&sources, &inputs, &env, &types);
            let (other_names, other_typed, other_checked) =
                analyze(&sources, &inputs, &env, &types);
            assert!(
                matches!(
                    owned_compilation_unit_view(
                        &sources,
                        &inputs,
                        &names,
                        &types,
                        &typed,
                        &other_checked
                    ),
                    Err(OwnedCompilationUnitViewError::MismatchedAnalysis)
                ),
                "same SourceId/bytes but independently authored ownership"
            );
            assert!(
                matches!(
                    owned_compilation_unit_view(
                        &sources,
                        &inputs,
                        &names,
                        &types,
                        &other_typed,
                        &checked
                    ),
                    Err(OwnedCompilationUnitViewError::MismatchedAnalysis)
                ),
                "same SourceId/bytes but independently authored typing"
            );
            assert!(
                matches!(
                    owned_compilation_unit_view(
                        &sources,
                        &inputs,
                        &other_names,
                        &types,
                        &typed,
                        &checked
                    ),
                    Err(OwnedCompilationUnitViewError::MismatchedAnalysis)
                ),
                "same SourceId/bytes but independently authored names"
            );
            let no_final =
                owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &checked)
                    .expect("ordinary source/name/type/ownership chain without final receipt");
            assert!(
                Index::new(&no_final).is_none(),
                "requires final type receipt"
            );
            let foreign_inputs = [if rooted {
                SourceUnitInput::new("root", "wrapper.ko", foreign_source, &foreign_file)
            } else {
                SourceUnitInput::memory_document(foreign_source, &foreign_file)
            }];
            assert!(
                owned_compilation_unit_view(
                    &sources,
                    &foreign_inputs,
                    &names,
                    &types,
                    &typed,
                    &checked
                )
                .is_err(),
                "same-offset foreign source"
            );
            let final_types =
                complete_compilation_unit_types(&sources, &inputs, &names, &types, typed.types())
                    .expect("final same-analysis type receipt")
                    .to_owned_receipt();
            let view =
                owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &checked)
                    .expect("one ordinary source/name/type/ownership chain");
            let view = view
                .with_final_types(&final_types)
                .expect("same final typed identity");
            let index = Index::new(&view).expect("complete ordinary view");
            let main = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.name() == "main")
                .unwrap()
                .id();
            let selected = nominate(&index, main);
            assert_eq!(
                selected.as_ref().err().copied(),
                rejected,
                "first rejecting nomination gate for {text}: {selected:?}"
            );
            if let Ok(plan) = selected {
                assert!(plan.coherent(&index).is_some());
                // Same-analysis IDs are not interchangeable just because they
                // refer to the same Int type or source file.
                let mut wrong = plan.clone();
                wrong.root_initializer = plan.writer_assignment_value;
                assert!(wrong.coherent(&index).is_none());
                let mut wrong = plan.clone();
                wrong.writer_binding_span = plan.wrapper_binding_span;
                assert!(wrong.coherent(&index).is_none());
                if let Some(print) = plan.writer_print.as_ref() {
                    let mut wrong = plan.clone();
                    wrong.writer_print.as_mut().unwrap().interpolation = print.argument;
                    assert!(wrong.coherent(&index).is_none());
                }
                assert_eq!(plan.lexical, main);
                assert_eq!(plan.root.source_unit(), plan.source_unit);
                assert_eq!(plan.writer_symbol.source_unit(), plan.source_unit);
                assert_eq!(plan.wrapper_symbol.source_unit(), plan.source_unit);
                assert_eq!(plan.root_initializer.source_unit(), plan.source_unit);
                assert_eq!(plan.writer_assignment.source_unit(), plan.source_unit);
                assert_eq!(plan.wrapper.source_unit(), plan.source_unit);
                assert_eq!(plan.ingress.source_unit(), plan.source_unit);
                assert_eq!(plan.root_span.source_id(), source);
                assert_eq!(plan.writer_assignment_span.source_id(), source);
                assert_eq!(plan.root_initializer_span.source_id(), source);
                assert_eq!(
                    plan.writer_assignment_target.source_unit(),
                    plan.source_unit
                );
                assert_eq!(plan.writer_assignment_value.source_unit(), plan.source_unit);
                assert_eq!(
                    plan.writer_assignment_operator == AssignmentOperator::AddAssign,
                    text.contains("+=")
                );
                assert_eq!(plan.writer_print.is_some(), text.contains("println"));
                if let Some(print) = &plan.writer_print {
                    assert_eq!(print.call.source_unit(), plan.source_unit);
                    assert!(matches!(print.target, UnitCallTarget::External(_)));
                    assert_eq!(print.argument.source_unit(), plan.source_unit);
                    assert_eq!(print.interpolation.source_unit(), plan.source_unit);
                    assert_eq!(print.span.source_id(), source);
                }
                assert_eq!(plan.writer.source_unit(), plan.source_unit);
                assert_ne!(plan.writer_span, plan.wrapper_span);
                assert_ne!(plan.ingress_span, plan.wrapper_span);
                assert!(
                    plan.calls
                        .windows(2)
                        .all(|w| w[0].0 != w[1].0 && w[0].1 != w[1].1)
                );
            }
        }
    }
}
