//! RCB05 exact ordinary-Unit receipt using the real CallablePlanner and arena.
//! The sealed final-type ordinary view must authenticate this source shape;
//! declaration ABI and independent SSA replay are also required. No model
//! proof, raw fact provider or generalized Value Function ABI can admit it.
use super::*;
use crate::ssa::{
    lowering_support::parse_integer_literal_text,
    unit_plan::generic_owned_identity::{self, SourceAuthority, SourceIndex},
};
use lang_frontend::{
    ownership_checking::OwnedCompilationUnitView,
    parser::{LiteralKind, StringPart},
    source::{SourceId, SourceMap},
    type_checking::{BuiltinType, NominalKind, UnitConstructionTarget},
};
use std::collections::HashMap;

mod worklist;
pub(super) use worklist::WorklistReceipt;
pub(in crate::ssa) use worklist::WorklistRequest;

/// Source anchors remain distinct. In particular the formal marker is not
/// the entry block origin, returned Name is not the whole Return expression,
/// and lexical block exit is not the Drop value_origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct AuthoredIdentity {
    pub(in crate::ssa) source: SourceAuthority,
    pub(in crate::ssa) caller: DeclarationId,
    pub(in crate::ssa) caller_item_span: Span,
    pub(in crate::ssa) worker_item_span: Span,
    pub(in crate::ssa) formal_marker: Span,
    pub(in crate::ssa) formal_parameter_span: Span,
    pub(in crate::ssa) returned_name_span: Span,
    pub(in crate::ssa) return_site_span: Span,
    pub(in crate::ssa) constructor_span: Span,
    pub(in crate::ssa) literal: UnitExpressionId,
    pub(in crate::ssa) literal_span: Span,
    pub(in crate::ssa) literal_value: i128,
    pub(in crate::ssa) formation_span: Span,
    pub(in crate::ssa) capture_reference_span: Span,
    pub(in crate::ssa) member_read_span: Span,
    pub(in crate::ssa) ingress_span: Span,
    pub(in crate::ssa) operand_span: Span,
    pub(in crate::ssa) read_spans: [Span; 2],
    pub(in crate::ssa) print_span: Span,
    pub(in crate::ssa) print_argument_span: Span,
    pub(in crate::ssa) print_space_span: Span,
    pub(in crate::ssa) tail_span: Span,
    pub(in crate::ssa) lexical_scope_span: Span,
    pub(in crate::ssa) drop_value_origin: Span,
}

/// Only the sealed ordinary OwnedCompilationUnitView can construct this
/// authority; a generic UnitLoweringFacts provider (constant/prepared/raw)
/// cannot supply it. Keep indexes and exact Unit templates together.
pub(in crate::ssa) struct OrdinaryIdentityAuthority<'a> {
    sources: &'a SourceMap,
    names: &'a ValidatedCompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    #[cfg(test)]
    owned: &'a dyn UnitLoweringFacts,
    parsed: Vec<&'a ParsedFile>,
    source_index: SourceIndex<'a>,
    templates: Vec<UnitFunctionTemplate>,
    by_target: BTreeMap<UnitCallableTarget, usize>,
}

impl<'a> OrdinaryIdentityAuthority<'a> {
    pub(in crate::ssa) fn from_view(
        view: &OwnedCompilationUnitView<'a, '_>,
    ) -> Result<Option<Self>, LoweringError> {
        // The ordinary indexed-local prepared path is not this contract.
        if view.indexed_local_lowering()?.is_some() || !view.ownership().deferred().is_empty() {
            return Ok(None);
        }
        let names = view.names();
        let typed = view.types();
        let owned = view.ownership();
        let mut inputs = HashMap::<SourceId, &'a ParsedFile>::new();
        for input in view.inputs() {
            let source = input.source_id();
            let parsed = input.parsed();
            if parsed.source_id() != source || inputs.insert(source, parsed).is_some() {
                return Err(LoweringError {
                    kind: LoweringErrorKind::MismatchedSource,
                    span: None,
                });
            }
        }
        let mut parsed = Vec::new();
        for roster in names.names().index().source_units() {
            if roster.id().index() != parsed.len() {
                return Err(LoweringError {
                    kind: LoweringErrorKind::MismatchedSource,
                    span: None,
                });
            }
            let selected = inputs.remove(&roster.source_id()).ok_or(LoweringError {
                kind: LoweringErrorKind::MismatchedSource,
                span: None,
            })?;
            parsed.push(selected);
        }
        if !inputs.is_empty() {
            return Err(LoweringError {
                kind: LoweringErrorKind::MismatchedSource,
                span: None,
            });
        }
        let source_index = SourceIndex::build(names, typed, owned);
        let templates = super::super::collect_templates(names, typed, &parsed)?;
        let by_target = templates
            .iter()
            .enumerate()
            .map(|(i, t)| (t.target, i))
            .collect::<BTreeMap<_, _>>();
        if by_target.len() != templates.len() {
            return Err(LoweringError {
                kind: LoweringErrorKind::InvalidModel,
                span: None,
            });
        }
        Ok(Some(Self {
            sources: view.sources(),
            names,
            typed,
            #[cfg(test)]
            owned,
            parsed,
            source_index,
            templates,
            by_target,
        }))
    }

    /// Internal source-stage check uses the SAME ordinary Unit index. This is
    /// not a separate capability and cannot publish a planner receipt.
    pub(in crate::ssa) fn source_nomination(
        &self,
        caller: DeclarationId,
        ingress: UnitExpressionId,
    ) -> Option<SourceAuthority> {
        let parsed = *self.parsed.get(ingress.source_unit().index())?;
        generic_owned_identity::authenticate(parsed, &self.source_index, caller, ingress)
    }

    /// Complete source authentication, including the actual constructor's
    /// authored scalar and exact projection. No heuristic by spelling or
    /// guessed literal values.
    pub(in crate::ssa) fn nominate(
        &self,
        caller: DeclarationId,
        ingress: UnitExpressionId,
    ) -> Option<AuthoredIdentity> {
        let unit = ingress.source_unit();
        let parsed = *self.parsed.get(unit.index())?;
        let ast = parsed.ast();
        let source = self.source_nomination(caller, ingress)?;
        let expr = |id: UnitExpressionId| {
            (id.source_unit() == unit).then_some(())?;
            ast.expressions().get(id.expression()).ok()
        };
        let int = self.typed.types().builtin(BuiltinType::Int)?;
        let ctor = self.typed.construction(source.constructor)?;
        let UnitConstructionTarget::Nominal(nominal) = ctor.target() else {
            return None;
        };
        let nominal_sig = self.typed.signatures().declaration(nominal)?.nominal()?;
        let [field] = nominal_sig.fields() else {
            return None;
        };
        if nominal_sig.kind() != NominalKind::Class
            || !nominal_sig.has_deinit()
            || !nominal_sig.type_parameters().is_empty()
            || !ctor.instance().type_arguments().is_empty()
            || field.symbol() != source.projected_field
            || field.ty() != int
            || ctor.expression() != source.constructor
            || !matches!(self.typed.types().get(ctor.result_type()),Some(UnitTypeKind::Nominal{declaration,arguments}) if *declaration==nominal&&arguments.is_empty())
        {
            return None;
        }
        let [mapping] = ctor.arguments() else {
            return None;
        };
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = expr(source.constructor)?.payload()
        else {
            return None;
        };
        let [actual] = arguments.as_slice() else {
            return None;
        };
        let literal = UnitExpressionId::new(unit, actual.value);
        if !matches!(
            ast.expressions().get(*callee).ok()?.payload(),
            Expression::Name
        ) || !type_arguments.is_empty()
            || actual.mode_marker.is_some()
            || actual.named_prefix.is_some()
            || (
                mapping.parameter_index(),
                mapping.evaluation_index(),
                mapping.parameter_symbol(),
                mapping.parameter_type(),
                mapping.argument(),
                mapping.mode(),
            ) != (
                0,
                0,
                Some(field.symbol()),
                int,
                literal,
                ParameterMode::Value,
            )
            || self.typed.expression_type(literal) != Some(int)
        {
            return None;
        }
        let literal_node = expr(literal)?;
        let Expression::Literal(LiteralKind::Integer(kind)) = literal_node.payload() else {
            return None;
        };
        let literal_span = literal_node.span();
        let literal_value =
            parse_integer_literal_text(self.sources.slice(literal_span).ok()?, *kind, literal_span)
                .ok()?;
        i32::try_from(literal_value).ok()?;
        let print_parts = |id: UnitExpressionId| {
            let Expression::Call { arguments, .. } = expr(id)?.payload() else {
                return None;
            };
            let [operand] = arguments.as_slice() else {
                return None;
            };
            let node = ast.expressions().get(operand.value).ok()?;
            let Expression::String { parts } = node.payload() else {
                return None;
            };
            Some((node.span(), parts.as_slice()))
        };
        let (
            print_argument_span,
            [
                StringPart::Interpolation {
                    expression: first, ..
                },
                StringPart::Text(space),
                StringPart::Interpolation {
                    expression: second, ..
                },
            ],
        ) = print_parts(source.print_call)?
        else {
            return None;
        };
        let (_, [StringPart::Text(tail)]) = print_parts(source.tail_call)? else {
            return None;
        };
        if [
            UnitExpressionId::new(unit, *first),
            UnitExpressionId::new(unit, *second),
        ] != source.reads
            || self.sources.slice(*space) != Ok(" ")
            || self.sources.slice(*tail) != Ok("tail")
        {
            return None;
        }
        let worker = UnitCallableTarget::Declaration(source.declaration);
        let signature = unit_callable_signature(self.typed, worker)?;
        let [formal] = signature.parameters() else {
            return None;
        };
        let formal_record = self
            .names
            .names()
            .source_units()
            .get(unit.index())?
            .resolution()
            .symbols()
            .get(source.formal.symbol().index())?;
        let caller_template = self.templates.get(
            *self
                .by_target
                .get(&UnitCallableTarget::Declaration(caller))?,
        )?;
        let worker_template = self.templates.get(*self.by_target.get(&worker)?)?;
        if caller_template.source_unit != unit
            || worker_template.source_unit != unit
            || caller_template.owner.is_some()
            || worker_template.owner.is_some()
            || caller_template.deinit
            || worker_template.deinit
            || !caller_template.type_parameters.is_empty()
            || worker_template.type_parameters.len() != 1
        {
            return None;
        }
        Some(AuthoredIdentity {
            source,
            caller,
            caller_item_span: caller_template.span,
            worker_item_span: worker_template.span,
            formal_marker: formal_record.span(),
            formal_parameter_span: formal.span(),
            returned_name_span: expr(source.returned_formal)?.span(),
            return_site_span: expr(source.return_site)?.span(),
            constructor_span: expr(source.constructor)?.span(),
            literal,
            literal_span,
            literal_value,
            formation_span: expr(source.formation)?.span(),
            capture_reference_span: expr(source.capture_reference)?.span(),
            member_read_span: expr(source.member_read)?.span(),
            ingress_span: expr(source.ingress)?.span(),
            operand_span: expr(source.operand)?.span(),
            read_spans: [expr(source.reads[0])?.span(), expr(source.reads[1])?.span()],
            print_span: expr(source.print_call)?.span(),
            print_argument_span,
            print_space_span: *space,
            tail_span: expr(source.tail_call)?.span(),
            lexical_scope_span: ast
                .statements()
                .get(source.lexical_scope.statement())
                .ok()?
                .span(),
            drop_value_origin: source.drop.value_origin(),
        })
    }

    /// Consume this private one-Unit authority in an isolated real planning
    /// transaction. It uses the same resolver, origin planner and arena as
    /// production, but never publishes an ingress or queues an instance.
    #[cfg(test)]
    pub(in crate::ssa) fn stage(
        self,
        caller: DeclarationId,
        ingress: UnitExpressionId,
    ) -> Result<Option<PrivateIdentityCandidate>, LoweringError> {
        let Some(authored) = self.nominate(caller, ingress) else {
            return Ok(None);
        };
        let source = authored.source;
        let missing = || lowering_error(LoweringErrorKind::MissingFact, authored.ingress_span);
        let call = self.typed.call(ingress).ok_or_else(missing)?;
        // Use the actual selected target and its actual concrete T argument.
        let target = UnitCallableTarget::Declaration(source.declaration);
        let [mapping] = call.arguments() else {
            return Err(missing());
        };
        if call.expression() != ingress
            || call.target() != UnitCallTarget::Declaration(source.declaration)
            || call.receiver().is_some()
            || call.aborts()
            || call.result_source() != lang_frontend::type_checking::CallableResultSource::Owned
            || call.instance().type_arguments() != [source.concrete]
            || call.return_type() != source.concrete
            || (
                mapping.parameter_index(),
                mapping.argument_index(),
                mapping.mode(),
                mapping.parameter_type(),
            ) != (0, 0, ParameterMode::Value, source.concrete)
            || mapping.crosses_thread()
            || self.owned.call_may_dispatch(ingress) != Some(true)
            || !self.owned.call_argument_completed(source.operand)
        {
            return Err(missing());
        }
        let mut resolved = super::super::resolve_unit_call_instance(
            self.typed,
            self.owned,
            target,
            call.instance().type_arguments().to_vec(),
            None,
            authored.ingress_span,
        )?;
        if resolved.key().target() != target
            || resolved.key().type_arguments() != [source.concrete]
            || resolved.key().static_self().is_some()
            || !resolved.key().callable_arguments().is_empty()
            || !resolved.delegation().is_empty()
        {
            return Err(missing());
        }
        let mut planner = CallablePlanner::new(
            self.names,
            &self.parsed,
            self.typed,
            self.owned,
            &self.templates,
            &self.by_target,
        );
        let caller_key = UnitFunctionInstanceKey::for_entry(caller);
        let caller_token = planner.reserve_source(&caller_key, authored.caller_item_span)?;
        let mut pending = BTreeSet::new();
        let token = planner
            .origin(
                caller_token,
                &BTreeMap::new(),
                source.operand,
                &mut pending,
                authored.operand_span,
            )?
            .ok_or_else(missing)?;
        if !pending.is_empty()
            || !matches!(planner.plan.callable(token),Some(CallableKey::Lambda{owner,expression}) if *owner==caller_token&&*expression==source.formation)
        {
            return Err(missing());
        }
        resolved.key.callable_arguments = vec![(0, token)];
        let worker_key = resolved.key().clone();
        let worker_token = planner.reserve_source(&worker_key, authored.worker_item_span)?;
        let substitutions = planner.substitutions(&worker_key, authored.worker_item_span)?;
        let signature = unit_callable_signature(self.typed, target).ok_or_else(missing)?;
        let [formal] = signature.parameters() else {
            return Err(missing());
        };
        let [type_param] = signature.type_parameters() else {
            return Err(missing());
        };
        if substitutions.len() != 1
            || substitutions.get(type_param) != Some(&source.concrete)
            || formal.symbol() != Some(source.formal)
            || formal.mode() != ParameterMode::Value
            || formal.ty() != signature.return_type()
            || resolve_concrete_type(self.typed, formal.ty(), &substitutions, None, formal.span())?
                != source.concrete
            || resolve_concrete_type(
                self.typed,
                signature.return_type(),
                &substitutions,
                None,
                authored.return_site_span,
            )? != source.concrete
        {
            return Err(missing());
        }
        // Private return reservation is from the exact same source token.
        // No terminal worker, pending queue or normal call site is published.
        let returned = UnitPlannedCallableReturn {
            callable: token,
            function_type: source.concrete,
        };
        if planner
            .plan
            .returns
            .insert(worker_token, returned)
            .is_some()
        {
            return Err(missing());
        }
        // The old production guard remains closed even in this private
        // candidate; the receipt does not authorize a Value callable.
        let ordinary_refusal = planner
            .validate_arguments(&worker_key, &substitutions, authored.worker_item_span)
            .expect_err("private stage must not authorize product Value parameter");
        if ordinary_refusal.kind != LoweringErrorKind::UnsupportedNode {
            return Err(ordinary_refusal);
        }
        let candidate = PrivateIdentityCandidate {
            authored,
            plan: planner.plan,
            caller_key,
            worker_key,
            caller_token,
            worker_token,
            token,
            returned,
        };
        if !candidate.is_exact_unpublished() {
            return Err(missing());
        }
        Ok(Some(candidate))
    }
}

/// Owned by the private probe. No accessor returns the UnitCallablePlan to
/// the real worklist or the physical driver; its arena is inspected in place.
#[cfg(test)]
pub(in crate::ssa) struct PrivateIdentityCandidate {
    authored: AuthoredIdentity,
    plan: UnitCallablePlan,
    caller_key: UnitFunctionInstanceKey,
    worker_key: UnitFunctionInstanceKey,
    caller_token: SourceToken,
    worker_token: SourceToken,
    token: CallableToken,
    returned: UnitPlannedCallableReturn,
}
#[cfg(test)]
impl PrivateIdentityCandidate {
    pub(in crate::ssa) fn authored(&self) -> &AuthoredIdentity {
        &self.authored
    }
    pub(in crate::ssa) fn is_exact_unpublished(&self) -> bool {
        let source = self.authored.source;
        self.caller_token != self.worker_token
            && self.caller_key == UnitFunctionInstanceKey::for_entry(self.authored.caller)
            && self.worker_key.target() == UnitCallableTarget::Declaration(source.declaration)
            && self.worker_key.static_self().is_none()
            && self.plan.source(self.caller_token) == Some(&self.caller_key)
            && self.plan.source(self.worker_token) == Some(&self.worker_key)
            && self.worker_key.callable_arguments() == [(0, self.token)]
            && self.worker_key.type_arguments() == [source.concrete]
            && matches!(self.plan.callable(self.token),Some(CallableKey::Lambda{owner,expression}) if *owner==self.caller_token&&*expression==source.formation)
            && self.returned.callable() == self.token
            && self.returned.function_type() == source.concrete
            && self.plan.callable_return(self.worker_token) == Some(self.returned)
            && self.plan.returns.len() == 1
            && self.plan.routes.is_empty()
            && !self.plan.is_pending_owned_instance(&self.worker_key)
            && self.plan.thin_owned_worker(&self.worker_key).is_none()
            && self.plan.scoped_worker(&self.worker_key).is_none()
    }
}
