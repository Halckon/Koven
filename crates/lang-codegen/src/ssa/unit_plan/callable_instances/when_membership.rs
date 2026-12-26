//! SPEC-0981：`when` 顺序容器条件隐式调用的可信比较函数实例，按右侧表达式登记。
use super::*;

impl UnitCallablePlan {
    pub(in crate::ssa) fn when_membership_key(
        &self,
        caller: SourceToken,
        receiver: UnitExpressionId,
    ) -> Option<&UnitFunctionInstanceKey> {
        self.when_membership_sites.get(&(caller, receiver))
    }
}

impl CallablePlanner<'_> {
    /// 为实例化后的函数体登记其中每个顺序容器条件的比较函数实例。
    pub(in crate::ssa::unit_plan) fn freeze_when_memberships(
        &mut self,
        caller: SourceToken,
        (source, body): (SourceUnitId, Span),
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
        static_self: Option<UnitTypeId>,
        pending: &mut BTreeSet<UnitFunctionInstanceKey>,
        runtime_demands: &mut BTreeMap<UnitTypeId, UnitRuntimeTypeDemand>,
    ) -> Result<(), LoweringError> {
        for fact in self.typed.sequential_when_memberships_in(source) {
            let span = self
                .parsed
                .get(source.index())
                .and_then(|file| {
                    let expressions = file.ast().expressions();
                    expressions.get(fact.receiver().expression()).ok()
                })
                .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, body))?
                .span();
            if !span_contains(body, span) {
                continue;
            }
            let element = resolve_concrete_type(
                self.typed,
                fact.element_type(),
                substitutions,
                static_self,
                span,
            )?;
            let route = resolve_unit_call_instance(
                self.typed,
                self.owned,
                UnitCallableTarget::Declaration(fact.helper()),
                vec![element],
                None,
                span,
            )?;
            for dependent in route.dependent_owner_types {
                runtime_demands
                    .entry(dependent)
                    .or_insert(UnitRuntimeTypeDemand::InstanceKeyOnly);
            }
            pending.insert(route.key.clone());
            self.plan
                .when_membership_sites
                .insert((caller, fact.receiver()), route.key);
        }
        Ok(())
    }
}
