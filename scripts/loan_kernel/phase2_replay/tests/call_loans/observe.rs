//! 观测侧只读取同轮 E2 交付、契约和 planner 实际动作。描述符的 end_span 不能证明已经结束。
use super::{Effect, Event, Evidence, Operand, Trace};
use crate::call_graph::Unit;
use lang_frontend::{
    ownership_checking::{
        CompilationUnitOwnership, LoanKind, OwnershipDeferredReason,
        UnitCallArgumentOwnershipKind as Contract, UnitDropPoint,
        UnitIterationCleanupAction as Cleanup, UnitLoanAction as Action, UnitLoanFact,
        UnitLoanTarget, UnitReceiverOwnershipFact, UnitReceiverOwnershipKind as Receiver,
        UnitReceiverOwnershipTarget, UnitValueDeliveryKind as Value, UnitValueDeliverySource,
    },
    type_checking::{
        ExpressionCategory, ParameterMode, UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId,
    },
};
use std::collections::BTreeSet;

impl Operand {
    fn contract(&self) -> Contract {
        match self.effect {
            Effect::Copy | Effect::Move | Effect::Temporary => Contract::Value,
            Effect::Shared => Contract::SharedLoan,
            Effect::Inout | Effect::Reserve => Contract::ExclusiveLoan,
        }
    }

    fn loan_matches(&self, loan: &UnitLoanFact) -> bool {
        self.parameter.is_some()
            && loan.call() == self.call
            && matches!(loan.target(), UnitLoanTarget::Place(p) if p.is_root() && Some(p.root()) == self.root)
            && matches!(
                (self.effect, loan.kind()),
                (Effect::Shared, LoanKind::Shared) | (Effect::Inout, LoanKind::Exclusive)
            )
            && loan.begin_span() == self.begin
            && loan.end_span() == self.call_span
            && loan.parameter_span() == Some(self.formal)
    }

    fn receiver_matches(&self, fact: &UnitReceiverOwnershipFact) -> bool {
        self.parameter.is_none()
            && fact.call() == self.call
            && fact.source() == UnitCallReceiverOrigin::Expression(self.argument)
            && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(p) if p.is_root() && Some(p.root()) == self.root)
            && matches!(
                (self.effect, fact.kind()),
                (Effect::Shared, Receiver::SharedLoan) | (Effect::Reserve, Receiver::ExclusiveLoan)
            )
            && fact.is_receiver_reservation() == (self.effect == Effect::Reserve)
            && fact.activation_point() == (self.effect == Effect::Reserve).then_some(self.call)
            && fact.begin_span() == self.begin
            && fact.end_span() == self.call_span
            && fact.receiver_type() == self.ty
            && fact.declaration_span() == Some(self.formal)
    }
}

impl Trace<'_> {
    pub(crate) fn verify(
        &self,
        unit: &Unit<'_>,
        owned: &CompilationUnitOwnership,
    ) -> Result<Evidence, String> {
        self.verify_calls(unit, owned, None)
    }

    pub(super) fn verify_calls(
        &self,
        unit: &Unit<'_>,
        owned: &CompilationUnitOwnership,
        deferred_branch: Option<UnitExpressionId>,
    ) -> Result<Evidence, String> {
        if !self.typed.is_same_analysis(unit.validated.types())
            || !owned.is_compatible_with(unit.validated)
        {
            return Err("B05: different analysis".into());
        }
        match owned.deferred() {
            [] if deferred_branch.is_none() => {}
            [row]
                if row.reason() == OwnershipDeferredReason::ResourceLifetime
                    && Some(row.expression()) == deferred_branch => {}
            _ => return Err("B05: different deferred ownership facts".into()),
        }
        self.contracts(owned)?;
        if !self.errors.is_empty() || !owned.diagnostics().is_empty() {
            if self.errors.is_empty() || owned.diagnostics().is_empty() {
                return Err("B05: different verdict".into());
            }
            // 错误会撤销整轮交付和动作。诊断的全序与标签由 A05 compare_observed 核销。
            if !owned.loans().is_empty()
                || !owned.value_deliveries().is_empty()
                || !owned.receiver_facts().is_empty()
                || !owned.loan_action_observations().is_empty()
            {
                return Err("B05: rejected unit retained ownership actions".into());
            }
            return Ok(Evidence::Rejected);
        }
        // E2 的进入与派发是静态调用点事实，只证明至少一条路径可达。
        for &call in &self.calls {
            if !owned.call_site_was_entered(call) || owned.call_may_dispatch(call) != Some(true) {
                return Err(format!(
                    "B05: missing entered or dispatchable call {call:?}"
                ));
            }
        }
        for a in self.operands.values() {
            if a.parameter.is_some() && !owned.call_argument_completed(a.argument) {
                return Err(format!("B05: missing completed argument at {:?}", a.span));
            }
        }
        self.deliveries(owned)?;
        if deferred_branch.is_some() {
            if !owned.loan_action_observations().is_empty() {
                return Err("B05: unexpected actions during resource deferral".into());
            }
            self.verify_source_order()?;
            return Ok(Evidence::DeliveriesOnly);
        }
        let mut catalogs = owned
            .loan_action_observations()
            .iter()
            .filter(|o| o.source() == self.unit);
        let actions = catalogs
            .next()
            .ok_or("B05: missing E2 action catalog")?
            .actions();
        if catalogs.next().is_some() {
            return Err("B05: duplicate E2 action catalog".into());
        }
        let gaps = self.verify_actions(actions)?;
        // 两张表各自核对后，仍须验证参考侧自身的跨表求值顺序。
        self.verify_source_order()?;
        Ok(if gaps.is_empty() {
            Evidence::ObservedPerTable
        } else {
            Evidence::UnpublishedEnds(gaps)
        })
    }

    fn contracts(&self, owned: &CompilationUnitOwnership) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for c in owned
            .call_argument_contracts()
            .iter()
            .filter(|c| self.calls.contains(&c.call()))
        {
            let a = self
                .operands
                .get(&c.argument())
                .ok_or("B05: extra E2 contract")?;
            let category = if a.root.is_some() {
                ExpressionCategory::Place
            } else {
                ExpressionCategory::Temporary
            };
            if !seen.insert(c.argument())
                || c.call() != a.call
                || Some(c.parameter_index()) != a.parameter
                || c.parameter_type() != a.ty
                || c.parameter_span() != Some(a.formal)
                || c.kind() != a.contract()
                || c.category() != category
                || c.crosses_thread()
                || c.argument_span() != a.span
                || c.loan_begin_span() != a.begin
                || c.call_span() != a.call_span
            {
                return Err(format!(
                    "B05: different E2 argument contract at {:?}",
                    a.span
                ));
            }
        }
        for c in owned
            .call_receiver_contracts()
            .iter()
            .filter(|c| self.calls.contains(&c.call()))
        {
            let UnitCallReceiverOrigin::Expression(id) = c.source() else {
                return Err("B05: different E2 receiver origin".into());
            };
            let a = self
                .operands
                .get(&id)
                .ok_or("B05: extra E2 receiver contract")?;
            if !seen.insert(id)
                || a.parameter.is_some()
                || c.target() != a.target
                || c.call() != a.call
                || c.receiver_type() != a.ty
                || c.category() != ExpressionCategory::Place
                || c.receiver_span() != a.span
                || c.declaration_span() != Some(a.formal)
                || c.kind() != a.contract()
                || c.call_span() != a.call_span
            {
                return Err("B05: different E2 receiver contract".into());
            }
        }
        if seen.len() != self.operands.len() {
            return Err("B05: missing E2 operand contract".into());
        }
        Ok(())
    }

    fn deliveries(&self, owned: &CompilationUnitOwnership) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        let mut values = Vec::new();
        for d in owned
            .value_deliveries()
            .iter()
            .filter(|d| self.calls.contains(&d.call()))
        {
            let a = self
                .operands
                .get(&d.argument())
                .ok_or("B05: extra E2 delivery")?;
            let effect = match d.kind() {
                Value::Move => Effect::Move,
                Value::Copy => Effect::Copy,
                Value::Temporary => Effect::Temporary,
            };
            let source = match d.source() {
                UnitValueDeliverySource::Place(p) if p.is_root() => Some(p.root()),
                UnitValueDeliverySource::Temporary(id) if *id == a.argument => None,
                _ => return Err("B05: different delivery source".into()),
            };
            if !seen.insert(d.argument())
                || d.call() != a.call
                || a.root != source
                || effect != a.effect
                || d.span() != a.span
                || d.parameter_span() != Some(a.formal)
            {
                return Err("B05: different E2 value delivery".into());
            }
            values.push(Event::Apply(effect, d.argument()));
        }
        let expected = self.events.iter().copied().filter(|event| {
            matches!(
                event,
                Event::Apply(Effect::Move | Effect::Copy | Effect::Temporary, _)
            )
        });
        if !expected.eq(values) {
            return Err("B05: different value delivery order".into());
        }
        for loan in owned
            .loans()
            .iter()
            .filter(|l| self.calls.contains(&l.call()))
        {
            self.loan(loan)?;
            if !seen.insert(loan.argument()) {
                return Err("B05: different E2 loan".into());
            }
        }
        for r in owned
            .receiver_facts()
            .iter()
            .filter(|r| self.calls.contains(&r.call()))
        {
            let a = self.receiver(r)?;
            if !seen.insert(a.argument) {
                return Err("B05: different E2 receiver fact".into());
            }
        }
        if seen.len() != self.operands.len() {
            return Err("B05: missing E2 delivery or loan".into());
        }
        Ok(())
    }

    fn receiver(&self, r: &UnitReceiverOwnershipFact) -> Result<&Operand, String> {
        let UnitCallReceiverOrigin::Expression(id) = r.source() else {
            return Err("B05: different E2 receiver".into());
        };
        self.operands
            .get(&id)
            .filter(|a| a.receiver_matches(r))
            .ok_or_else(|| "B05: different receiver token".into())
    }

    fn loan(&self, loan: &UnitLoanFact) -> Result<&Operand, String> {
        self.operands
            .get(&loan.argument())
            .filter(|a| a.loan_matches(loan))
            .ok_or_else(|| "B05: different argument token".into())
    }

    // 按 planner 发布顺序核销指定函数内的实际动作。无正常返回证据的形态由调用契约预先划定，
    // 不能把意外漏掉的 End 降格为范围外。
    pub(crate) fn verify_actions(
        &self,
        actions: &[Action],
    ) -> Result<Vec<UnitExpressionId>, String> {
        let mut actual = vec![];
        for action in actions {
            let event = match action {
                Action::Begin(l) if self.calls.contains(&l.call()) => {
                    let a = self.loan(l)?;
                    Event::Apply(a.effect, a.argument)
                }
                Action::ReceiverBegin(r) if self.calls.contains(&r.call()) => {
                    Event::Apply(Effect::Shared, self.receiver(r)?.argument)
                }
                Action::ReceiverReserve(r) if self.calls.contains(&r.call()) => {
                    Event::Apply(Effect::Reserve, self.receiver(r)?.argument)
                }
                Action::ReceiverActivate(r) if self.calls.contains(&r.call()) => {
                    Event::Activate(self.receiver(r)?.argument)
                }
                Action::ReceiverEnd(end) if self.calls.contains(&end.receiver().call()) => {
                    Event::End(self.receiver(end.receiver())?.argument)
                }
                Action::Cleanup {
                    point,
                    action: Cleanup::EndCallLoan(l),
                } if self.calls.contains(&l.call()) => {
                    if *point != UnitDropPoint::CallReturn(l.call()) {
                        return Err("B05: different E2 end point".into());
                    }
                    Event::End(self.loan(l)?.argument)
                }
                Action::Cleanup {
                    action: Cleanup::EndReceiverLoan(r),
                    ..
                } if self.calls.contains(&r.call()) => {
                    return Err("B05: unexpected receiver unwind".into());
                }
                _ => continue,
            };
            actual.push(event);
        }
        let mut gaps = vec![];
        let mut expected = vec![];
        for &event in &self.events {
            match event {
                Event::Apply(Effect::Move | Effect::Copy | Effect::Temporary, _) => continue,
                Event::End(id) => {
                    let a = self.operands.get(&id).ok_or("B05: unknown end")?;
                    if a.parameter.is_some()
                        && (a.effect == Effect::Inout
                            || matches!(a.target, UnitCallTarget::Symbol(_))
                            || a.root
                                .is_some_and(|r| self.roots[&r].mode != ParameterMode::Value))
                    {
                        gaps.push(id);
                        continue;
                    }
                }
                _ => {}
            }
            expected.push(event);
        }
        if expected != actual {
            return Err(format!(
                "B05: different loan actions: expected {expected:?}, observed {actual:?}"
            ));
        }
        Ok(gaps)
    }
}
