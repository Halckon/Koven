//! Authenticate direct, synchronous uses of a borrowed callback formal before
//! lowering may forward independently checked capture permissions. This witness
//! cannot grant a loan, change the ordinary callable-view ABI, or prove loan ends.

use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureSource,
    },
    type_checking::BuiltinType,
};
use std::cell::OnceCell;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BorrowedCallbackCustody {
    pub(in crate::ssa) formation: UnitExpressionId,
    pub(in crate::ssa) callable: CallableToken,
    pub(in crate::ssa) argument_index: usize,
    // Physical worker slot, including a trusted extension receiver when present.
    pub(in crate::ssa) parameter_index: usize,
    pub(in crate::ssa) extension: Option<UnitSymbolId>,
    pub(in crate::ssa) worker: UnitFunctionInstanceKey,
    pub(in crate::ssa) formal: UnitSymbolId,
    pub(in crate::ssa) invokes: BTreeSet<UnitExpressionId>,
    pub(in crate::ssa) captures: BTreeMap<UnitSymbolId, LoanKind>,
    pub(in crate::ssa) capture_order: Vec<UnitSymbolId>,
    /// Direct calls inside the worker that pass the callback formal itself on to a
    /// helper's borrowed callback formal; each helper gets its own private variant.
    pub(in crate::ssa) forwards: Vec<BorrowedForward>,
}

/// One hop of a borrowed callback formal handed, unchanged, to a helper declaration.
/// The helper's formal obeys the same direct-only discipline as the worker's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BorrowedForward {
    pub(in crate::ssa) call: UnitExpressionId,
    pub(in crate::ssa) argument_index: usize,
    pub(in crate::ssa) target: UnitCallableTarget,
    pub(in crate::ssa) parameter_index: usize,
    pub(in crate::ssa) formal: UnitSymbolId,
    pub(in crate::ssa) invokes: BTreeSet<UnitExpressionId>,
    pub(in crate::ssa) forwards: Vec<BorrowedForward>,
}

impl BorrowedCallbackCustody {
    /// The hop whose private variant serves `call`, searched through every level.
    pub(in crate::ssa) fn forward(&self, call: UnitExpressionId) -> Option<&BorrowedForward> {
        fn find(hops: &[BorrowedForward], call: UnitExpressionId) -> Option<&BorrowedForward> {
            hops.iter().find_map(|hop| {
                (hop.call == call)
                    .then_some(hop)
                    .or_else(|| find(&hop.forwards, call))
            })
        }
        find(&self.forwards, call)
    }
}

/// Maximum chain of helper hops a callback formal may be forwarded through.
const MAX_FORWARD_DEPTH: usize = 4;

type FormalUses = (BTreeSet<UnitExpressionId>, Vec<(UnitExpressionId, usize)>);

type Offsets = (usize, usize);
type CapturedSlots = (BTreeMap<UnitSymbolId, LoanKind>, Vec<UnitSymbolId>);

#[derive(Default)]
pub(super) struct Evidence {
    captures: OnceCell<BTreeMap<UnitExpressionId, Vec<usize>>>,
    refs: OnceCell<BTreeMap<UnitSymbolId, Vec<(SourceUnitId, Span)>>>,
    syntax: BTreeMap<SourceUnitId, SourceUses>,
    invocations: BTreeMap<UnitSymbolId, Option<FormalUses>>,
}

#[derive(Default)]
struct SourceUses {
    direct: BTreeMap<Offsets, Option<(UnitExpressionId, Span)>>,
    // Plain unnamed name arguments: the enclosing call, argument index and call span.
    forwarded: BTreeMap<Offsets, Option<(UnitExpressionId, usize, Span)>>,
    // Prefix max of nested lambda end offsets. Any such enclosing lambda
    // would retain or reenter the callback outside a direct worker use.
    lambdas: Vec<(usize, usize)>,
}

fn offsets(span: Span) -> Offsets {
    (span.start(), span.end())
}

impl SourceUses {
    fn index(parsed: &ParsedFile, source: SourceUnitId) -> Self {
        let expressions = parsed.ast().expressions();
        let mut result = Self::default();
        for (id, node) in expressions.iter() {
            match node.payload() {
                Expression::Lambda { .. } => result.lambdas.push(offsets(node.span())),
                Expression::Call {
                    callee, arguments, ..
                } => {
                    for (index, argument) in arguments.iter().enumerate() {
                        let Ok(value) = expressions.get(argument.value) else {
                            continue;
                        };
                        if argument.named_prefix.is_none()
                            && argument.mode_marker.is_none()
                            && matches!(value.payload(), Expression::Name)
                        {
                            result
                                .forwarded
                                .entry(offsets(value.span()))
                                .and_modify(|existing| *existing = None)
                                .or_insert(Some((
                                    UnitExpressionId::new(source, id),
                                    index,
                                    node.span(),
                                )));
                        }
                    }
                    let Ok(callee) = expressions.get(*callee) else {
                        continue;
                    };
                    if matches!(callee.payload(), Expression::Name) {
                        result
                            .direct
                            .entry(offsets(callee.span()))
                            .and_modify(|existing| *existing = None)
                            .or_insert(Some((UnitExpressionId::new(source, id), node.span())));
                    }
                }
                _ => {}
            }
        }
        result.lambdas.sort_unstable();
        let mut max_end = 0;
        for (_, end) in &mut result.lambdas {
            max_end = max_end.max(*end);
            *end = max_end;
        }
        result
    }

    fn nested_in_lambda(&self, span: Span) -> bool {
        let end = self
            .lambdas
            .partition_point(|&(start, _)| start <= span.start());
        self.lambdas[..end]
            .last()
            .is_some_and(|&(_, max_end)| max_end >= span.end())
    }
}

impl Evidence {
    fn capture_rows(
        &self,
        owned: &dyn UnitLoweringFacts,
        typed: &CompilationUnitTypes,
        formation: UnitExpressionId,
    ) -> Option<Option<CapturedSlots>> {
        let index = self.captures.get_or_init(|| {
            let mut index = BTreeMap::<_, Vec<_>>::new();
            for (i, row) in owned.captures().iter().enumerate() {
                index.entry(row.lambda()).or_default().push(i);
            }
            index.retain(|_, rows| {
                rows.iter()
                    .any(|&i| owned.captures()[i].borrow_kind() == Some(LoanKind::Exclusive))
            });
            index
        });
        let Some(rows) = index.get(&formation) else {
            return Some(None);
        };
        let mut captures = BTreeMap::new();
        let mut order = Vec::with_capacity(rows.len());
        for &i in rows {
            let capture = owned.captures().get(i)?;
            let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
                return None;
            };
            if capture.mode() != ClosureCaptureMode::Shared
                || capture.effect() != ClosureCaptureEffect::Borrow
                || symbol.source_unit() != formation.source_unit()
                || typed.symbol_type(symbol) != Some(capture.ty())
                || captures.insert(symbol, capture.borrow_kind()?).is_some()
            {
                return None;
            }
            order.push(symbol);
        }
        Some(Some((captures, order)))
    }

    /// Every use of `formal` inside its worker: direct invocations, and plain
    /// arguments handed to another call (resolved and checked by the planner).
    #[allow(clippy::too_many_arguments)]
    fn formal_uses(
        &mut self,
        names: &ValidatedCompilationUnitNames,
        parsed: &ParsedFile,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        worker_source: SourceUnitId,
        worker_span: Span,
        formal: UnitSymbolId,
    ) -> Option<&FormalUses> {
        let refs = self.refs.get_or_init(|| {
            let mut index = BTreeMap::<_, Vec<_>>::new();
            for reference in names.names().references() {
                if let UnitReferenceTarget::Symbol(symbol) = reference.target() {
                    index
                        .entry(*symbol)
                        .or_default()
                        .push((reference.source_unit(), reference.span()));
                }
            }
            for spans in index.values_mut() {
                spans.sort_unstable_by_key(|&(source, span)| (source, offsets(span)));
                spans.dedup_by_key(|(source, span)| (*source, offsets(*span)));
            }
            index
        });
        let calls = self
            .syntax
            .entry(worker_source)
            .or_insert_with(|| SourceUses::index(parsed, worker_source));
        self.invocations
            .entry(formal)
            .or_insert_with(|| {
                let mut invokes = BTreeSet::new();
                let mut forwards = Vec::new();
                for &(source, span) in refs.get(&formal)? {
                    if source != worker_source || !span_contains(worker_span, span) {
                        return None;
                    }
                    if let Some(direct) = calls.direct.get(&offsets(span)) {
                        let (id, call_span) = (*direct)?;
                        let invocation = typed.call(id)?;
                        // Generic templates type the invocation by the formal's own
                        // return parameter; lowering checks the concrete thunk return.
                        if !span_contains(worker_span, call_span)
                            || calls.nested_in_lambda(call_span)
                            || invocation.target() != UnitCallTarget::FunctionValue
                            || invocation.receiver().is_some()
                            || invocation.borrow_return().is_some()
                            || invocation.aborts()
                            || owned.call_may_dispatch(id) != Some(true)
                            || !invokes.insert(id)
                        {
                            return None;
                        }
                        continue;
                    }
                    let (id, argument_index, call_span) =
                        (*calls.forwarded.get(&offsets(span))?)?;
                    if !span_contains(worker_span, call_span)
                        || calls.nested_in_lambda(call_span)
                        || forwards.iter().any(|&(call, _)| call == id)
                    {
                        return None;
                    }
                    forwards.push((id, argument_index));
                }
                (!invokes.is_empty() || !forwards.is_empty()).then_some((invokes, forwards))
            })
            .as_ref()
    }
}

impl CallablePlanner<'_> {
    /// Record the proof only alongside an already frozen direct dispatch.
    /// Missing proof never authorizes the exclusive capture in the ordinary ABI.
    pub(super) fn freeze_borrowed_callback_custody(
        &mut self,
        caller: SourceToken,
        call: &UnitCallDescriptor,
    ) {
        let Some(proof) = self.borrowed_callback_custody(caller, call) else {
            return;
        };
        let site = call.expression();
        self.plan
            .borrowed_callback_formation
            .entry((caller, proof.formation))
            .and_modify(|prior| {
                if *prior != Some(site) {
                    *prior = None;
                }
            })
            .or_insert(Some(site));
        self.plan
            .borrowed_callback_custody
            .insert((caller, site), proof);
    }

    fn borrowed_callback_custody(
        &mut self,
        caller: SourceToken,
        call: &UnitCallDescriptor,
    ) -> Option<BorrowedCallbackCustody> {
        let site = call.expression();
        let route = self.plan.call_site(caller, site)?;
        let worker = route.dispatch_key()?.clone();
        let worker = &worker;
        let UnitCallableTarget::Declaration(target) = worker.target() else {
            return None;
        };
        let unit = self.typed.types().builtin(BuiltinType::Unit)?;
        let template = self.templates.get(*self.by_target.get(&worker.target())?)?;
        let signature = unit_callable_signature(self.typed, worker.target())?;
        // A trusted or range extension takes its receiver as an ordinary leading shared
        // formal, so the callback's entity slot follows it; methods keep a real receiver.
        let extension =
            signature.trusted_extension().is_some() || signature.range_extension().is_some();
        let receiver_ok = match call.receiver() {
            None => signature.receiver().is_none(),
            Some(receiver) => extension && receiver.mode() == ParameterMode::Borrow,
        };
        if call.target() != UnitCallTarget::Declaration(target)
            || !route.delegation().is_empty()
            || !worker.callable_arguments().is_empty()
            || worker.deinit_owner().is_some()
            || worker.static_self().is_some()
            || !receiver_ok
            || call.borrow_return().is_some()
            || call.aborts()
            || self.owned.call_may_dispatch(site) != Some(true)
        {
            return None;
        }
        if template.owner.is_some() || !signature.has_body() {
            return None;
        }
        // Generic callees are monomorphized per instance: compare against the formal's
        // concrete type under this worker's own substitutions.
        let worker_substitutions = self.substitutions(worker, template.span).ok()?;
        // A value-returning worker or callback is admitted only for plain scalar results;
        // the caller and the private worker then exchange that value like any direct call.
        let worker_return = resolve_concrete_type(
            self.typed,
            signature.return_type(),
            &worker_substitutions,
            None,
            template.span,
        )
        .ok()?;
        if worker_return != call.return_type() || !self.scalar_or_unit(worker_return, unit) {
            return None;
        }

        let parsed_caller = self.parsed.get(site.source_unit().index())?;
        let expressions = parsed_caller.ast().expressions();
        let call_node = expressions.get(site.expression()).ok()?;
        let Expression::Call { arguments, .. } = call_node.payload() else {
            return None;
        };
        if arguments.len() != call.arguments().len() {
            return None;
        }
        let mut proof = None;
        let mut seen_arguments = BTreeSet::new();
        for mapping in call.arguments() {
            let argument_index = mapping.argument_index();
            let parameter_index = mapping.parameter_index();
            let formation =
                UnitExpressionId::new(site.source_unit(), arguments.get(argument_index)?.value);
            if !seen_arguments.insert(argument_index)
                || !self.owned.call_argument_completed(formation)
            {
                return None;
            }
            let Some(callable) = self.plan.borrowed_argument(caller, formation) else {
                continue;
            };
            if !matches!(self.plan.callable(callable), Some(CallableKey::Lambda {
                owner, expression
            }) if *owner == caller && *expression == formation)
            {
                continue;
            }
            let Some((captures, capture_order)) = self
                .scoped_borrowed_evidence
                .capture_rows(self.owned, self.typed, formation)?
            else {
                continue;
            };
            let caller_key = self.plan.source(caller)?;
            let caller_template = self
                .templates
                .get(*self.by_target.get(&caller_key.target())?)?;
            let syntax = self
                .scoped_borrowed_evidence
                .syntax
                .entry(site.source_unit())
                .or_insert_with(|| SourceUses::index(parsed_caller, site.source_unit()));
            if caller_key.deinit_owner().is_some()
                || caller_template.source_unit != site.source_unit()
                || !span_contains(caller_template.span, call_node.span())
                || syntax.nested_in_lambda(call_node.span())
            {
                return None;
            }
            let parameter = signature.parameters().get(parameter_index)?;
            let formal = parameter.symbol()?;
            let expected = resolve_concrete_type(
                self.typed,
                parameter.ty(),
                &worker_substitutions,
                None,
                parameter.span(),
            )
            .ok()?;
            let mapped = resolve_concrete_type(
                self.typed,
                mapping.parameter_type(),
                &BTreeMap::new(),
                None,
                parameter.span(),
            )
            .ok()?;
            if proof.is_some()
                || formal.source_unit() != template.source_unit
                || parameter.mode() != ParameterMode::Borrow
                || mapping.mode() != ParameterMode::Borrow
                || mapped != expected
                || self.typed.expression_type(formation) != Some(expected)
                || !matches!(self.typed.types().get(expected), Some(UnitTypeKind::Function {
                     move_only: false, return_type, ..
                }) if self.scalar_or_unit(*return_type, unit))
                || !matches!(
                    expressions.get(formation.expression()).ok()?.payload(),
                    Expression::Lambda {
                        move_span: None,
                        ..
                    }
                )
                || !matches!(self.owned.callable_origin(formation).map(|fact| fact.origin()),
                    Some(UnitCallableOrigin::Lambda(actual)) if actual == formation)
            {
                return None;
            }
            let (source_unit, span) = (template.source_unit, template.span);
            let mut visited = BTreeSet::from([worker.target()]);
            let (invokes, forwards) =
                self.formal_tree(source_unit, span, formal, 0, &mut visited)?;
            proof = Some(BorrowedCallbackCustody {
                formation,
                callable,
                argument_index,
                // Entity slot of the callback formal in the lowered worker.
                parameter_index: parameter_index + usize::from(extension),
                extension: signature
                    .extension_receiver_symbol()
                    .filter(|_| extension && call.receiver().is_some()),
                worker: worker.clone(),
                formal,
                invokes,
                captures,
                capture_order,
                forwards,
            });
        }
        proof
    }

    /// Resolve a formal's direct invocations and, recursively, every helper it is
    /// forwarded to. Each helper must be a plain body-carrying declaration taking the
    /// callback as its last, borrowed argument; recursion through a cycle is refused.
    fn formal_tree(
        &mut self,
        source_unit: SourceUnitId,
        span: Span,
        formal: UnitSymbolId,
        depth: usize,
        visited: &mut BTreeSet<UnitCallableTarget>,
    ) -> Option<(BTreeSet<UnitExpressionId>, Vec<BorrowedForward>)> {
        let (invokes, forward_uses) = self
            .scoped_borrowed_evidence
            .formal_uses(
                self.names,
                self.parsed.get(source_unit.index())?,
                self.typed,
                self.owned,
                source_unit,
                span,
                formal,
            )?
            .clone();
        let mut forwards = Vec::with_capacity(forward_uses.len());
        for (call_id, argument_index) in forward_uses {
            if depth >= MAX_FORWARD_DEPTH {
                return None;
            }
            let call = self.typed.call(call_id)?;
            let UnitCallTarget::Declaration(declaration) = call.target() else {
                return None;
            };
            let target = UnitCallableTarget::Declaration(declaration);
            if call.receiver().is_some()
                || call.borrow_return().is_some()
                || call.aborts()
                || self.owned.call_may_dispatch(call_id) != Some(true)
                || argument_index.checked_add(1) != Some(call.arguments().len())
                || !visited.insert(target)
            {
                return None;
            }
            let mapping = call
                .arguments()
                .iter()
                .find(|mapping| mapping.argument_index() == argument_index)?;
            let signature = unit_callable_signature(self.typed, target)?;
            let helper = self.templates.get(*self.by_target.get(&target)?)?;
            let (helper_source, helper_span) = (helper.source_unit, helper.span);
            let parameter = signature.parameters().get(mapping.parameter_index())?;
            let helper_formal = parameter.symbol()?;
            if helper.owner.is_some()
                || !signature.has_body()
                || signature.receiver().is_some()
                || signature.extension_receiver_symbol().is_some()
                || mapping.mode() != ParameterMode::Borrow
                || parameter.mode() != ParameterMode::Borrow
                || helper_formal.source_unit() != helper_source
                || !matches!(
                    self.typed.types().get(parameter.ty()),
                    Some(UnitTypeKind::Function {
                        move_only: false,
                        ..
                    })
                )
            {
                return None;
            }
            let (helper_invokes, helper_forwards) = self.formal_tree(
                helper_source,
                helper_span,
                helper_formal,
                depth + 1,
                visited,
            )?;
            // A helper stays visited: each appears once in the whole tree, so every
            // forwarding call names exactly one private variant.
            forwards.push(BorrowedForward {
                call: call_id,
                argument_index,
                target,
                parameter_index: mapping.parameter_index(),
                formal: helper_formal,
                invokes: helper_invokes,
                forwards: helper_forwards,
            });
        }
        Some((invokes, forwards))
    }

    fn scalar_or_unit(&self, ty: UnitTypeId, unit: UnitTypeId) -> bool {
        ty == unit
            || matches!(
                self.typed.types().get(ty),
                Some(UnitTypeKind::Builtin(
                    BuiltinType::Boolean
                        | BuiltinType::Char
                        | BuiltinType::Byte
                        | BuiltinType::Short
                        | BuiltinType::Int
                        | BuiltinType::Long
                        | BuiltinType::UByte
                        | BuiltinType::UShort
                        | BuiltinType::UInt
                        | BuiltinType::ULong
                        | BuiltinType::Float
                        | BuiltinType::Double
                ))
            )
    }
}
