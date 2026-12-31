//! Source-qualified CF-X03 factory identity and completed whole-Unit plan.
//! Private test scope and host-authorized production pair remain distinct.
use super::*;
use crate::{
    name_resolution::DeclarationId,
    ownership_checking::{
        ConstructionDeliveryKind, ConstructionRootKind, UnitConstructionOwnershipPlan,
    },
    type_checking::{CallableResultSource, UnitConstructionTarget},
};
use std::collections::BTreeMap;

#[cfg(feature = "e2-two-source-test-support")]
thread_local! {
    static PRIVATE_PAIR: std::cell::Cell<Option<[crate::source::SourceId;2]>> = const {
        std::cell::Cell::new(None)
    };
}

/// Explicit private E2 test scope; no default/public compiler capability.
#[cfg(feature = "e2-two-source-test-support")]
#[doc(hidden)]
pub fn with_private_factory_pair<T>(
    pair: [crate::source::SourceId; 2],
    work: impl FnOnce() -> T,
) -> T {
    assert_ne!(pair[0], pair[1]);
    PRIVATE_PAIR.with(|slot| {
        assert!(slot.get().is_none(), "nested private factory pair");
        slot.set(Some(pair));
    });
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            PRIVATE_PAIR.with(|slot| slot.set(None));
        }
    }
    let _reset = Reset;
    work()
}

pub(in crate::ownership_checking::compilation_unit) fn private_pair()
-> Option<[crate::source::SourceId; 2]> {
    #[cfg(feature = "e2-two-source-test-support")]
    {
        PRIVATE_PAIR.with(std::cell::Cell::get)
    }
    #[cfg(not(feature = "e2-two-source-test-support"))]
    {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct FactorySource {
    pub(in crate::ownership_checking::compilation_unit) declaration: DeclarationId,
    pub(in crate::ownership_checking::compilation_unit) call: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) construction: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) sibling_source: crate::source::SourceId,
    pub(in crate::ownership_checking::compilation_unit) literal: UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit) resource: UnitTypeId,
    pub(in crate::ownership_checking::compilation_unit) nominal: DeclarationId,
    pub(in crate::ownership_checking::compilation_unit) field: UnitSymbolId,
}

impl FactorySource {
    /// Authenticate the already completed, source-qualified construction plan
    /// selected uniquely by the caller's immutable Unit roster. No scan and no
    /// synthesis: the actual field delivery and heap obligation must match.
    pub(in crate::ownership_checking::compilation_unit) fn authenticates_construction_plan(
        self,
        plan: &UnitConstructionOwnershipPlan,
    ) -> bool {
        let Some(obligation) = plan.root_obligation() else {
            return false;
        };
        let [delivery] = plan.deliveries() else {
            return false;
        };
        plan.construction() == self.construction
            && plan.target() == UnitConstructionTarget::Nominal(self.nominal)
            && plan.terminating_operand().is_none()
            && obligation.construction() == self.construction
            && obligation.result_type() == self.resource
            && obligation.kind() == ConstructionRootKind::HeapOwner
            && delivery.construction() == self.construction
            && delivery.argument() == self.literal
            && delivery.parameter_symbol() == Some(self.field)
            && delivery.parameter_index() == 0
            && delivery.evaluation_index() == 0
            && delivery.kind() == ConstructionDeliveryKind::DeliverTemporary
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit) struct PendingFactoryAcquisition {
    pub(in crate::ownership_checking::compilation_unit) source: FactorySource,
    pub(in crate::ownership_checking::compilation_unit) root: UnitSymbolId,
    pub(in crate::ownership_checking::compilation_unit) origin: Span,
    pub(in crate::ownership_checking::compilation_unit) project_pair:
        Option<[crate::source::SourceId; 2]>,
}

// Build this exactly once, after every source has supplied its actual
// construction rows. A duplicate identity is ambiguous, never first-wins.
pub(in crate::ownership_checking::compilation_unit) struct FactoryPlans<'a>(
    BTreeMap<UnitExpressionId, Option<&'a UnitConstructionOwnershipPlan>>,
);

impl<'a> FactoryPlans<'a> {
    pub(in crate::ownership_checking::compilation_unit) fn new(
        rows: impl IntoIterator<Item = &'a UnitConstructionOwnershipPlan>,
    ) -> Self {
        let mut index = BTreeMap::new();
        for row in rows {
            index
                .entry(row.construction())
                .and_modify(|slot| *slot = None)
                .or_insert(Some(row));
        }
        Self(index)
    }

    fn unique(&self, construction: UnitExpressionId) -> Option<&'a UnitConstructionOwnershipPlan> {
        self.0.get(&construction).copied().flatten()
    }
}

impl PreparedPartialResource {
    // The receipt is usable only with its dedicated authenticated consumer.
    pub(in crate::ownership_checking::compilation_unit) fn has_unconsumed_factory(&self) -> bool {
        self.pending_factory.is_some()
    }

    pub(in crate::ownership_checking::compilation_unit) fn factory_scope_matches(&self) -> bool {
        let Some(pending) = self.pending_factory else {
            return false;
        };
        let Some(pair) = pending.project_pair.or_else(private_pair) else {
            return false;
        };
        let caller = pending.origin.source_id();
        let sibling = pending.source.sibling_source;
        caller != sibling && pair.contains(&caller) && pair.contains(&sibling)
    }

    // Re-authenticate the pending binding against this exact receipt and
    // actual typed direct call, then match the unique final sibling plan.
    // The source Watch already authenticated the authored body and exact
    // constructor descriptor; no type-only fallback or synthesized drop.
    pub(in crate::ownership_checking::compilation_unit) fn checked_pending_factory(
        &self,
        typed: &CompilationUnitTypes,
        plans: &FactoryPlans<'_>,
    ) -> Option<FactorySource> {
        let pending = self.pending_factory?;
        let source = pending.source;
        let column = self.additional?;
        let sentinel = self.ordinary()?;
        let call = typed.call(source.call)?;
        let caller = self.callable.source_unit();
        if self.guarded.is_some()
            || self.absent_arm != 0
            || self.reinit.is_some()
            || self.propagation.is_some()
            || self.early.is_some()
            || !self.propagation_drops.is_empty()
            || self.late_peer_closes.is_some()
            || self.third_acquisition.is_some()
            || self.acquisitions.is_some()
            || self.inter_acquisition_drop.is_some()
            || self.suffix_errors.is_some()
            || self.preceding != 2
            || self.root != pending.root
            || self.original != pending.origin
            || self.resource != source.resource
            || typed.symbol_type(self.root) != Some(source.resource)
            || self.root.source_unit() != caller
            || source.call.source_unit() != caller
            || self.control.source_unit() != caller
            || source.construction.source_unit() == caller
            || source.literal.source_unit() != source.construction.source_unit()
            || source.field.source_unit() != caller
            || call.expression() != source.call
            || call.target() != UnitCallTarget::Declaration(source.declaration)
            || call.return_type() != source.resource
            || call.result_source() != CallableResultSource::Owned
            || call.receiver().is_some()
            || !call.arguments().is_empty()
            || !call.instance().type_arguments().is_empty()
            || call.aborts()
            || call.prints_line()
            || typed.expression_type(source.call) != Some(source.resource)
            || typed.expression_falls_through(source.call) != Some(true)
            || !column.opposite
            || column.rank != 0
            || column.split.is_some()
            || column.root == self.root
            || column.resource != source.resource
            || column.propagation.is_some()
            || column.error_drop.is_some()
            || column.callee == self.callee
            || column.callee == UnitCallableTarget::Declaration(source.declaration)
            || self.callee == UnitCallableTarget::Declaration(source.declaration)
            || sentinel.point() != UnitDropPoint::ControlTransfer(self.returned)
            || sentinel.is_conditional_temporary()
            || !matches!(sentinel.target(), UnitDropTarget::Named(root)
                if root != self.root && root != column.root && root.source_unit() == caller)
        {
            return None;
        }
        source
            .authenticates_construction_plan(plans.unique(source.construction)?)
            .then_some(source)
    }
}

// Independent registry/body check for the full-pipeline handoff.
// The unique actual completed plan was checked by product validation above;
// no synthetic construction or alternate root can authorize the view.
impl PreparedPartialResource {
    /// Some(None): ordinary proof. Some(Some(..)): exact authorized factory.
    /// None: pending factory receipt without its authority.
    #[doc(hidden)]
    pub fn factory_acquisition(&self) -> Option<Option<(UnitExpressionId, DeclarationId)>> {
        let Some(pending) = self.pending_factory else {
            return Some(None);
        };
        self.factory_scope_matches()
            .then_some(Some((pending.source.call, pending.source.declaration)))
    }

    /// Exact host-authorized pair; private observations have no Project authority.
    #[doc(hidden)]
    pub fn project_factory_sources(&self) -> Option<[crate::source::SourceId; 2]> {
        self.pending_factory?.project_pair
    }

    #[cfg(feature = "e2-two-source-test-support")]
    #[doc(hidden)]
    pub fn private_factory_acquisition(&self) -> Option<Option<(UnitExpressionId, DeclarationId)>> {
        self.factory_acquisition()
    }

    pub(in crate::ownership_checking) fn factory_matches(
        &self,
        inputs: &[crate::name_resolution::SourceUnitInput<'_>],
        names: &crate::name_resolution::ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
    ) -> bool {
        if self.pending_factory.is_none() {
            return true;
        }
        self.check_factory_source(inputs, names, typed).is_some()
    }

    fn check_factory_source(
        &self,
        inputs: &[crate::name_resolution::SourceUnitInput<'_>],
        names: &crate::name_resolution::ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
    ) -> Option<()> {
        use crate::{
            name_resolution::SymbolKind,
            parser::{
                Expression, FunctionBody, FunctionForm, Item, NameMarker, Statement, StringPart,
                VariableKind,
            },
        };
        let pending = self.pending_factory?;
        let pair = pending.project_pair.or_else(private_pair)?;
        let proof = pending.source;
        let unit = self.callable.source_unit();
        let sibling = proof.construction.source_unit();
        let index = names.names().index();
        if pending.project_pair.is_none() && (inputs.len() != 2 || index.source_units().len() != 2)
        {
            return None;
        }
        let source_id = |id: crate::name_resolution::SourceUnitId| {
            let row = index.source_units().get(id.index())?;
            (row.id() == id && row.project_name().is_none()).then_some(row.source_id())
        };
        let caller_id = source_id(unit)?;
        let sibling_id = source_id(sibling)?;
        if caller_id != pending.origin.source_id()
            || sibling_id != proof.sibling_source
            || caller_id == sibling_id
            || !pair.contains(&caller_id)
            || !pair.contains(&sibling_id)
        {
            return None;
        }
        let file = |source| {
            let mut rows = inputs.iter().filter(|input| input.source_id() == source);
            let parsed = rows.next()?.parsed();
            (rows.next().is_none() && parsed.source_id() == source).then_some(parsed)
        };
        let caller = file(caller_id)?;
        let producer = file(sibling_id)?;
        if !caller.roots().contains(&self.callable.item()) {
            return None;
        }
        let column = self.additional?;
        for (call, expected) in [(self.call, self.callee), (column.call, column.callee)] {
            let UnitCallableTarget::Declaration(expected) = expected else {
                return None;
            };
            let declared = index.declarations().get(expected.index())?;
            let actual = typed.call(call)?;
            if expected == proof.declaration
                || declared.id() != expected
                || declared.source_unit() != sibling
                || declared.name_span().source_id() != sibling_id
                || actual.target() != UnitCallTarget::Declaration(expected)
                || actual.expression() != call
                || declared.kind() != SymbolKind::Function
            {
                return None;
            }
        }
        let ast = caller.ast();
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
        } = ast.items().get(self.callable.item()).ok()?.payload()
        else {
            return None;
        };
        let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let [first, _, _, _, _, _] = elements.as_slice() else {
            return None;
        };
        let Statement::LocalVariable { declaration } = ast.statements().get(*first).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(marker),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let symbol = names
            .names()
            .source_units()
            .get(unit.index())?
            .resolution()
            .symbols()
            .get(pending.root.symbol().index())?;
        if parameters.len() != 1
            || !type_parameters.is_empty()
            || *marker != pending.origin
            || symbol.span() != *marker
            || symbol.id() != pending.root.symbol()
            || symbol.kind() != SymbolKind::Variable
            || symbol.is_synthetic()
            || proof.call != UnitExpressionId::new(unit, *initializer)
            || !matches!(ast.expressions().get(*initializer).ok()?.payload(),
                Expression::Call{arguments,type_arguments,..} if arguments.is_empty()&&type_arguments.is_empty())
        {
            return None;
        }
        let declaration = index.declarations().get(proof.declaration.index())?;
        if declaration.id() != proof.declaration
            || declaration.source_unit() != sibling
            || declaration.kind() != SymbolKind::Function
            || declaration.name_span().source_id() != sibling_id
            || !producer.roots().contains(&declaration.root())
        {
            return None;
        }
        let ast = producer.ast();
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Expression { expression, .. },
                    ..
                },
            ..
        } = ast.items().get(declaration.root()).ok()?.payload()
        else {
            return None;
        };
        if !parameters.is_empty()
            || !type_parameters.is_empty()
            || proof.construction != UnitExpressionId::new(sibling, *expression)
        {
            return None;
        }
        // The exclusive private receipt has one construction lookup, never a
        // new per-candidate Unit scan.
        let mut rows = typed
            .constructions()
            .iter()
            .filter(|row| row.expression() == proof.construction);
        let ctor = rows.next()?;
        let [argument] = ctor.arguments() else {
            return None;
        };
        if rows.next().is_some()
            || ctor.result_type() != proof.resource
            || ctor.target() != UnitConstructionTarget::Nominal(proof.nominal)
            || !ctor.instance().type_arguments().is_empty()
            || argument.argument() != proof.literal
            || argument.parameter_symbol() != Some(proof.field)
            || argument.parameter_index() != 0
            || argument.category() != crate::type_checking::ExpressionCategory::Temporary
            || Some(argument.parameter_type()) != typed.types().builtin(BuiltinType::String)
            || typed.expression_type(proof.construction) != Some(proof.resource)
            || typed.expression_falls_through(proof.construction) != Some(true)
            || argument.evaluation_index() != 0
            || !matches!(ast.expressions().get(proof.literal.expression()).ok()?.payload(),
                Expression::String{parts,..} if parts.iter().all(|part|matches!(part,StringPart::Text(_))))
        {
            return None;
        }
        Some(())
    }
}
