#[path = "map_iteration.rs"]
mod map_iteration;
use super::*;
use crate::{
    parser::ForBinding,
    type_checking::{
        SequentialIterationBinding, SequentialIterationComponent, SequentialIterationDescriptor,
    },
};

/// Recovery types can describe the shape of a value whose evaluation is incomplete.
/// Track that distinction during checking and restore it with callable trials.
#[derive(Clone, Default)]
pub(super) struct IterationRecovery {
    pub(super) revision: usize,
    expressions: BTreeSet<usize>,
    pub(super) bindings: BTreeSet<SymbolId>,
    pub(super) sources: BTreeSet<usize>,
    pub(super) loop_exits: Vec<super::while_flow::PendingLoopExits>,
    pub(super) suppressed: bool,
    pub(super) discovered_loops: BTreeSet<usize>,
    pub(super) abrupt_expressions: BTreeSet<usize>,
    pub(super) ordinary_abrupt_expressions: BTreeSet<usize>,
    pub(super) abrupt_statements: BTreeSet<usize>,
    pub(super) unreachable_loop_jumps: BTreeSet<usize>,
    pub(super) boolean_edges: BTreeMap<usize, super::pending_boolean::PendingBooleanEdges>,
    pub(super) deferred_argument_entries: BTreeMap<usize, BTreeSet<SymbolId>>,
}

impl IterationRecovery {
    pub(super) fn is_pending(&self, expression: ExpressionId) -> bool {
        self.expressions.contains(&expression.index())
    }

    pub(super) fn observe(&mut self, expression: ExpressionId) {
        self.revision += 1;
        self.expressions.insert(expression.index());
    }
}

impl Checker<'_> {
    pub(super) fn note_pending_iteration_binding(&mut self, marker: NameMarker) {
        if let NameMarker::Present(span) = marker
            && let Some(symbol) = self.symbol_at(span)
        {
            self.iteration_recovery.bindings.insert(symbol);
        }
    }

    /// 类型与 binding 先封闭，再检查 body；错误恢复不向下游泄漏半份计划。
    pub(super) fn check_sequential_iteration(
        &mut self,
        statement: StatementId,
        binding: &ForBinding,
        source: ExpressionId,
        body: StatementId,
    ) -> Result<bool, TypeCheckingError> {
        let diagnostic_start = self.diagnostics.len();
        let checked = self.check_expression(source, None, None)?;
        let source_type = checked.ty;
        if !self.pending_expression_exit(source, checked.falls_through) {
            self.iteration_recovery
                .abrupt_statements
                .insert(statement.index());
        }
        let source_pending = self.iteration_recovery.is_pending(source);
        if source_pending {
            self.iteration_recovery.sources.insert(source.index());
            match binding {
                ForBinding::Name(marker) => self.note_pending_iteration_binding(*marker),
                ForBinding::Destructuring { names, .. } => {
                    for &marker in names {
                        self.note_pending_iteration_binding(marker);
                    }
                }
            }
        }
        if let Some((constructor, key, value)) = self.map_parts(source_type) {
            let reaches_body = !self
                .iteration_recovery
                .abrupt_statements
                .contains(&statement.index());
            self.check_loop_paths(checked.falls_through, reaches_body, |checker| {
                checker.check_map_iteration(
                    statement,
                    binding,
                    source,
                    body,
                    source_type,
                    constructor,
                    key,
                    value,
                    diagnostic_start,
                )
            })?;
            return Ok(checked.falls_through);
        }
        let provider = match self.kind(source_type) {
            TypeKind::Builtin(BuiltinType::IntRange) => Some((
                crate::type_checking::IterationProvider::NumericRange(BuiltinType::Int),
                self.builtin(BuiltinType::Int),
            )),
            TypeKind::Builtin(BuiltinType::LongRange) => Some((
                crate::type_checking::IterationProvider::NumericRange(BuiltinType::Long),
                self.builtin(BuiltinType::Long),
            )),
            TypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::View,
                arguments,
            } if arguments.len() == 1 => Some((
                crate::type_checking::IterationProvider::RangeView,
                arguments[0],
            )),
            _ => self.container_parts(source_type).map(|(kind, element)| {
                (
                    crate::type_checking::IterationProvider::Sequential(kind),
                    element,
                )
            }),
        };
        let element = provider.map(|(_, element)| element);
        let mut plan_binding = None;
        if !self.iteration_type_poisoned(source_type) {
            if let Some(element) = element {
                if !self.iteration_type_poisoned(element) {
                    plan_binding = self.iteration_binding(binding, element)?;
                }
            } else {
                let span = self.ast().expressions().get(source)?.span();
                self.emit_iteration_error(
                    self.invalid_iteration_source_code,
                    "for source requires a compiler-bound sequential container, View, IntRange or LongRange",
                    span,
                    source_type,
                )?;
            }
        }
        if plan_binding.is_none() {
            let error = self.error_type();
            match binding {
                ForBinding::Name(marker) => self.set_marker_symbol(*marker, error),
                ForBinding::Destructuring { names, .. } => {
                    for marker in names {
                        self.set_marker_symbol(*marker, error);
                    }
                }
            }
        }
        self.check_iteration_body_flow(statement, checked.falls_through, body)?;
        let span = self.ast().statements().get(statement)?.span();
        let upstream_error = self
            .input_error_spans
            .iter()
            .any(|primary| primary.start() >= span.start() && primary.end() <= span.end());
        if self.diagnostics.len() == diagnostic_start
            && !upstream_error
            && !source_pending
            && let (Some((provider, element_type)), Some(binding)) = (provider, plan_binding)
        {
            self.iterations.push(SequentialIterationDescriptor {
                statement,
                source,
                source_type,
                provider,
                element_type,
                binding,
            });
        }
        Ok(checked.falls_through)
    }

    pub(super) fn check_iteration_body(
        &mut self,
        statement: StatementId,
        body: StatementId,
    ) -> Result<(), TypeCheckingError> {
        self.check_iteration_body_flow(statement, true, body)
    }

    fn check_iteration_body_flow(
        &mut self,
        statement: StatementId,
        ordinary: bool,
        body: StatementId,
    ) -> Result<(), TypeCheckingError> {
        let reaches_body = !self
            .iteration_recovery
            .abrupt_statements
            .contains(&statement.index());
        self.check_loop_paths(ordinary, reaches_body, |checker| {
            checker.check_repeating_flow(None, body, true)
        })?;
        Ok(())
    }

    fn iteration_binding(
        &mut self,
        binding: &ForBinding,
        element: TypeId,
    ) -> Result<Option<SequentialIterationBinding>, TypeCheckingError> {
        match binding {
            ForBinding::Name(marker) => {
                Ok(self.iteration_symbol(*marker, element)?.map(|symbol| {
                    symbol.map_or(
                        SequentialIterationBinding::Discard,
                        SequentialIterationBinding::Name,
                    )
                }))
            }
            ForBinding::Destructuring {
                names,
                left_paren_span,
                right_paren_span,
            } => {
                let pattern = self.sources.span(
                    self.parsed.source_id(),
                    left_paren_span.start(),
                    right_paren_span.map_or(left_paren_span.end(), |span| span.end()),
                )?;
                let nominal = match self.kind(element).clone() {
                    TypeKind::Nominal { nominal, arguments } => self
                        .nominals
                        .iter()
                        .find(|d| d.id() == nominal)
                        .cloned()
                        .map(|d| (d, arguments)),
                    _ => None,
                };
                let Some((descriptor, arguments)) =
                    nominal.filter(|(d, _)| d.kind() == NominalKind::ValueClass)
                else {
                    self.emit_iteration_error(
                        self.invalid_iteration_pattern_code,
                        "for destructuring requires a concrete value class element",
                        pattern,
                        element,
                    )?;
                    return Ok(None);
                };
                if names.len() != descriptor.fields().len() {
                    self.emit_with_label(
                        self.destructuring_arity_code,
                        "value class destructuring must bind every component exactly once",
                        pattern,
                        self.symbol_spans[descriptor.id().symbol().index()],
                        format!("expected {} bindings", descriptor.fields().len()),
                    )?;
                    return Ok(None);
                }
                let substitutions = descriptor
                    .type_parameters()
                    .iter()
                    .copied()
                    .zip(arguments)
                    .collect::<BTreeMap<_, _>>();
                let mut components = Vec::new();
                for (&marker, &field) in names.iter().zip(descriptor.fields()) {
                    let ty = self
                        .symbol_type(field)
                        .ok_or(TypeCheckingError::InvalidExternalBinding)?;
                    let ty = self.substitute_type(ty, &substitutions)?;
                    if self.iteration_type_poisoned(ty) {
                        return Ok(None);
                    }
                    let Some(symbol) = self.iteration_symbol(marker, ty)? else {
                        return Ok(None);
                    };
                    if symbol.is_some() && self.private_field_inaccessible(field, pattern) {
                        self.emit_iteration_error(
                            self.invalid_iteration_pattern_code,
                            "for destructuring cannot bind a private field outside its declaring classifier",
                            pattern,
                            element,
                        )?;
                        return Ok(None);
                    }
                    components.push(SequentialIterationComponent { field, symbol, ty });
                }
                Ok(Some(SequentialIterationBinding::Destructure(components)))
            }
        }
    }

    fn emit_iteration_error(
        &mut self,
        code: DiagnosticCode,
        message: &str,
        span: Span,
        ty: TypeId,
    ) -> Result<(), TypeCheckingError> {
        // 只为诊断定位解开包装，不赋予 wrapped source/provider 能力。
        let mut declaration_type = ty;
        while let TypeKind::Nullable(inner)
        | TypeKind::StaticSelf(inner)
        | TypeKind::EnumCase { root: inner, .. } = self.kind(declaration_type)
        {
            declaration_type = *inner;
        }
        if let TypeKind::Nominal { nominal, .. } = self.kind(declaration_type) {
            self.emit_with_label(
                code,
                message,
                span,
                self.symbol_spans[nominal.symbol().index()],
                "type declared here",
            )
        } else {
            self.emit(code, message, span)
        }
    }

    /// 复合类型中的 recovery 也不能成为 provider 或 projection 的精确事实。
    fn iteration_type_poisoned(&self, ty: TypeId) -> bool {
        let mut pending = vec![ty];
        while let Some(ty) = pending.pop() {
            match self.kind(ty) {
                TypeKind::Error | TypeKind::Deferred(_) => return true,
                TypeKind::Nullable(inner)
                | TypeKind::StaticSelf(inner)
                | TypeKind::EnumCase { root: inner, .. } => pending.push(*inner),
                TypeKind::Nominal { arguments, .. } | TypeKind::Intrinsic { arguments, .. } => {
                    pending.extend(arguments)
                }
                TypeKind::Function {
                    parameters,
                    return_type,
                    ..
                } => {
                    pending.extend(parameters.iter().map(|parameter| parameter.ty));
                    pending.push(*return_type);
                }
                _ => {}
            }
        }
        false
    }

    /// 外层 None 表示恢复 marker；内层 None 表示真实 discard，不创建 symbol。
    fn iteration_symbol(
        &mut self,
        marker: NameMarker,
        ty: TypeId,
    ) -> Result<Option<Option<SymbolId>>, TypeCheckingError> {
        let NameMarker::Present(span) = marker else {
            return Ok(None);
        };
        if self.sources.slice(span)? == "_" {
            return Ok(Some(None));
        }
        let Some(symbol) = self.symbol_at(span) else {
            return Ok(None);
        };
        self.set_symbol(symbol, ty);
        Ok(Some(Some(symbol)))
    }
}
