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
    pub(in crate::ssa) parameter_index: usize,
    pub(in crate::ssa) worker: UnitFunctionInstanceKey,
    pub(in crate::ssa) formal: UnitSymbolId,
    pub(in crate::ssa) invokes: BTreeSet<UnitExpressionId>,
    pub(in crate::ssa) captures: BTreeMap<UnitSymbolId, LoanKind>,
    pub(in crate::ssa) capture_order: Vec<UnitSymbolId>,
}

type Offsets = (usize, usize);
type CapturedSlots = (BTreeMap<UnitSymbolId, LoanKind>, Vec<UnitSymbolId>);

#[derive(Default)]
pub(super) struct Evidence {
    captures: OnceCell<BTreeMap<UnitExpressionId, Vec<usize>>>,
    refs: OnceCell<BTreeMap<UnitSymbolId, Vec<(SourceUnitId, Span)>>>,
    syntax: BTreeMap<SourceUnitId, SourceUses>,
    invocations: BTreeMap<UnitSymbolId, Option<BTreeSet<UnitExpressionId>>>,
}

#[derive(Default)]
struct SourceUses {
    direct: BTreeMap<Offsets, Option<(UnitExpressionId, Span)>>,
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
                Expression::Call { callee, .. } => {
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

    fn direct_invocations(
        &mut self,
        names: &ValidatedCompilationUnitNames,
        parsed: &ParsedFile,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        worker: &UnitFunctionTemplate,
        formal: UnitSymbolId,
    ) -> Option<&BTreeSet<UnitExpressionId>> {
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
            .entry(worker.source_unit)
            .or_insert_with(|| SourceUses::index(parsed, worker.source_unit));
        self.invocations
            .entry(formal)
            .or_insert_with(|| {
                let mut invokes = BTreeSet::new();
                for &(source, span) in refs.get(&formal)? {
                    if source != worker.source_unit || !span_contains(worker.span, span) {
                        return None;
                    }
                    let (id, call_span) = (*calls.direct.get(&offsets(span))?)?;
                    let invocation = typed.call(id)?;
                    if !span_contains(worker.span, call_span)
                        || calls.nested_in_lambda(call_span)
                        || invocation.target() != UnitCallTarget::FunctionValue
                        // Generic templates type the invocation by the formal's own
                        // return parameter; lowering checks the concrete thunk return.
                        || invocation.receiver().is_some()
                        || invocation.borrow_return().is_some()
                        || invocation.aborts()
                        || owned.call_may_dispatch(id) != Some(true)
                        || !invokes.insert(id)
                    {
                        return None;
                    }
                }
                (!invokes.is_empty()).then_some(invokes)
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
        let worker = route.dispatch_key()?;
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
            let invokes = self.scoped_borrowed_evidence.direct_invocations(
                self.names,
                self.parsed.get(template.source_unit.index())?,
                self.typed,
                self.owned,
                template,
                formal,
            )?;
            proof = Some(BorrowedCallbackCustody {
                formation,
                callable,
                argument_index,
                // Entity slot of the callback formal in the lowered worker.
                parameter_index: parameter_index + usize::from(extension),
                worker: worker.clone(),
                formal,
                invokes: invokes.clone(),
                captures,
                capture_order,
            });
        }
        proof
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
