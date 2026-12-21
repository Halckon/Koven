//! 正式结果只验证静态位置与来源。没有动作目录时不把描述符的 end_span 当作归还事件。
use super::{Program, Unit};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, CompilationUnitOwnership,
        ConstructionDeliveryKind, ConstructionRootKind, LoanKind, OwnershipDeferredReason,
        UnitCallArgumentOwnershipKind as Contract, UnitCallableOrigin as Origin,
        UnitClosureCaptureSource, UnitLoanTarget, UnitValueDeliveryKind, UnitValueDeliverySource,
        kernel_projection::shadow::{ShadowOutcome, kernel_verdicts},
    },
    parser::Expression,
    type_checking::{ExpressionCategory, UnitCallableTarget, UnitExpressionId},
};

impl Program<'_> {
    pub(super) fn observe(&self, unit: &Unit<'_>) -> Result<(), String> {
        let f = self.f;
        if !f.typed.is_same_analysis(unit.validated.types()) {
            return Err("different analysis".into());
        }
        let shadow = kernel_verdicts(
            unit.snapshot.sources(),
            &unit.snapshot.inputs(),
            f.names,
            f.typed,
            &[f.ast.source_id()],
        );
        let owned = unit.observe()?;
        let compared = shadow.compare(owned.diagnostics());
        let functions = f
            .names
            .index()
            .declarations()
            .iter()
            .filter(|d| d.kind() == SymbolKind::Function)
            .count();
        if compared.len() != functions
            || compared
                .iter()
                .any(|r| r.outcome != ShadowOutcome::Agree { rejected: false })
        {
            return Err(format!("different kernel verdicts: {compared:?}"));
        }
        if !owned.is_compatible_with(unit.validated)
            || !owned.diagnostics().is_empty()
            || !matches!(owned.deferred(), [d] if d.expression() == self.split && d.reason() == OwnershipDeferredReason::ResourceLifetime)
            || !owned.formed_owned_locals().is_empty()
            || !owned.drops().is_empty()
            || !owned.loan_action_observations().is_empty()
        {
            return Err("expected conditional resource deferral without published cleanup".into());
        }
        self.resource_facts(&owned)?;
        self.calls(&owned)
    }

    fn resource_facts(&self, owned: &CompilationUnitOwnership) -> Result<(), String> {
        let f = self.f;
        let ctor = f
            .typed
            .construction(self.init)
            .ok_or("missing constructor")?;
        let [plan] = owned.construction_plans() else {
            return Err("expected a construction plan".into());
        };
        let ([delivery], [field]) = (plan.deliveries(), ctor.arguments()) else {
            return Err("missing field delivery".into());
        };
        if plan.construction() != self.init
            || plan.target() != ctor.target()
            || plan.terminating_operand().is_some()
            || !matches!(plan.root_obligation(), Some(root) if root.construction() == self.init && root.result_type() == self.take.ty && root.kind() == ConstructionRootKind::HeapOwner)
            || delivery.construction() != self.init
            || delivery.argument() != field.argument()
            || delivery.parameter_symbol() != field.parameter_symbol()
            || delivery.kind() != ConstructionDeliveryKind::Copy
            || delivery.parameter_index() != 0
            || delivery.evaluation_index() != 0
        {
            return Err("different construction or field delivery".into());
        }
        let [moved] = owned.value_deliveries() else {
            return Err("expected one static handoff".into());
        };
        if moved.call() != self.take.site
            || moved.argument() != self.take.argument
            || moved.kind() != UnitValueDeliveryKind::Move
            || moved.span() != f.expression(self.take.argument.expression())?.span()
            || moved.parameter_span() != Some(self.take.formal)
            || !matches!(moved.source(), UnitValueDeliverySource::Place(p) if p.is_root() && p.root() == self.root)
        {
            return Err("different transferred owner".into());
        }
        let [capture] = owned.captures() else {
            return Err("expected one static capture".into());
        };
        let lambda = self.invoke.argument;
        if !owned.lambda_was_entered(lambda)
            || !matches!(owned.closure(lambda), Some(c) if !c.move_owned())
            || capture.lambda() != lambda
            || capture.source() != UnitClosureCaptureSource::Symbol(self.root)
            || capture.ty() != self.take.ty
            || capture.mode() != ClosureCaptureMode::Shared
            || capture.effect() != ClosureCaptureEffect::Borrow
            || capture.reference_span() != f.expression(self.read.argument.expression())?.span()
            || owned.callable_origin(lambda).map(|o| o.origin()) != Some(Origin::Lambda(lambda))
        {
            return Err("different shared callback capture".into());
        }
        Ok(())
    }

    fn calls(&self, owned: &CompilationUnitOwnership) -> Result<(), String> {
        let f = self.f;
        let span = |id: UnitExpressionId| f.expression(id.expression()).map(|n| n.span());
        let dispatched = |site: UnitExpressionId, origin| -> Result<(), String> {
            let Expression::Call { callee, .. } = *f.expression(site.expression())?.payload()
            else {
                return Err("expected call syntax".into());
            };
            let callee = f.id(callee);
            let fact = owned
                .callable_origin(callee)
                .ok_or("missing callee origin")?;
            if !owned.call_site_was_entered(site)
                || owned.call_may_dispatch(site) != Some(true)
                || fact.origin() != origin
                || fact.span() != span(callee)?
            {
                return Err("different callable source or dispatch".into());
            }
            Ok(())
        };
        dispatched(self.indirect, Origin::Parameter(self.invoke.parameter))?;
        for call in [
            self.runs[0].0,
            self.runs[1].0,
            self.take,
            self.invoke,
            self.read,
        ] {
            dispatched(
                call.site,
                Origin::KnownFunction(UnitCallableTarget::Declaration(call.target)),
            )?;
            let contracts: Vec<_> = owned.call_argument_contracts_for(call.site).collect();
            let [c] = contracts.as_slice() else {
                return Err("missing unary contract".into());
            };
            let place = call == self.take || call == self.read;
            let kind = if call == self.take {
                Contract::Value
            } else {
                Contract::SharedLoan
            };
            let category = if place {
                ExpressionCategory::Place
            } else {
                ExpressionCategory::Temporary
            };
            if !owned.call_argument_completed(call.argument)
                || c.argument() != call.argument
                || c.parameter_index() != 0
                || c.kind() != kind
                || c.category() != category
                || c.crosses_thread()
                || c.argument_span() != span(call.argument)?
                || c.loan_begin_span() != c.argument_span()
                || c.call_span() != span(call.site)?
                || c.parameter_span() != Some(call.formal)
                || c.parameter_type() != call.ty
            {
                return Err("different argument binding".into());
            }
            let loans: Vec<_> = owned.loans_ending_at(call.site).collect();
            if call == self.take && loans.is_empty() {
                continue;
            }
            let [loan] = loans.as_slice() else {
                return Err("missing shared loan".into());
            };
            let target = match loan.target() {
                UnitLoanTarget::Place(p) => {
                    call == self.read && p.is_root() && p.root() == self.root
                }
                UnitLoanTarget::Temporary(id) => !place && *id == call.argument,
                _ => false,
            };
            if !target
                || loan.argument() != call.argument
                || loan.kind() != LoanKind::Shared
                || loan.begin_span() != span(call.argument)?
                || loan.end_span() != span(call.site)?
                || loan.parameter_span() != Some(call.formal)
            {
                return Err("different shared call loan".into());
            }
        }
        Ok(())
    }
}
