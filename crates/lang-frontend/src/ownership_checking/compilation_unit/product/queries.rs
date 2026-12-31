//! Read-only loan, delivery and cleanup queries.
use super::*;

impl CompilationUnitOwnership {
    /// 活跃 initializer 被 return 放弃时，已求值来源 token 的结束观察片。
    #[must_use]
    pub fn borrow_call_prefix_ends(&self) -> &[UnitBorrowCallPrefixEndFact] {
        &self.borrow_call_prefix_ends
    }

    /// 无 receiver、owned-result 的 declaration/symbol/external 调用中，Exclusive
    /// owned 名称根实参因 return/break/continue 放弃调用前缀的实际结束事件。
    /// 排除借用绑定、provider 来源/绑定、投影、临时值和借用结果。
    /// 保持真实动作顺序；空列表不证明其它 loan 的状态，abort 不产生 unwind。
    #[must_use]
    pub fn exclusive_call_prefix_ends(&self) -> &[UnitExclusiveCallPrefixEndFact] {
        &self.exclusive_call_prefix_ends
    }

    /// owned/Borrow/Inout 具名根、字段、具体 this 及首层直接根/字段来源借用绑定的 Shared receiver 实际 unwind 观测。
    /// 观察 return/break/continue 和具名或临时普通类方法实参中 `?` 退出的子 token，不结束来源 lease 或父 loan。
    /// 不提供正常返回、reservation 或完整 receiver loan-end 流。
    #[must_use]
    pub fn receiver_call_prefix_ends(&self) -> &[UnitReceiverCallPrefixEndFact] {
        &self.receiver_call_prefix_ends
    }

    /// owned/Borrow/Inout 具名根、字段、具体 this 及首层直接根/字段来源借用绑定的 Shared receiver 正常退休 token。
    /// 普通类临时接收者限同一调用存在实际 `?` 退出。
    /// 绑定 operand 与 canonical source lease 身份分开，不把子结束当作父 binding 结束。
    /// 不提供跨事务顺序、完整 receiver 流或动态执行次数；前缀退出另行查询。
    #[must_use]
    pub fn receiver_call_return_ends(&self) -> &[UnitReceiverCallReturnEndFact] {
        &self.receiver_call_return_ends
    }

    /// 返回源码/调用顺序稳定的有效同步 loans。
    #[must_use]
    pub fn loans(&self) -> &[UnitLoanFact] {
        &self.loans
    }

    /// 返回由指定 call 建立的 loan 描述符，按所属 call identity 筛选。
    /// 此查询不表示实际 loan-end 事件；借用结果的来源可延续到后续消费边界。
    pub fn loans_ending_at(&self, call: UnitExpressionId) -> impl Iterator<Item = &UnitLoanFact> {
        self.loans.iter().filter(move |loan| loan.call() == call)
    }

    /// 返回源码/调用顺序稳定的有效 Value deliveries。
    #[must_use]
    pub fn value_deliveries(&self) -> &[UnitValueDeliveryFact] {
        &self.value_deliveries
    }

    /// 返回已批准的 String 显式复制效果。
    #[must_use]
    pub fn string_effects(&self) -> &[UnitStringOwnershipEffect] {
        &self.string_effects
    }
    /// 查询已批准的 String 显式复制效果。
    #[must_use]
    pub fn string_effect(&self, expression: UnitExpressionId) -> Option<UnitStringOwnershipEffect> {
        self.string_effects
            .iter()
            .copied()
            .find(|effect| effect.expression() == expression)
    }

    /// 返回源码顺序稳定的 intrinsic Rc retain/payload-borrow effects。
    #[must_use]
    pub fn rc_effects(&self) -> &[UnitRcOwnershipEffect] {
        &self.rc_effects
    }

    /// 返回源码顺序稳定的 construction ordered-delivery/root plans。
    #[must_use]
    pub fn construction_plans(&self) -> &[UnitConstructionOwnershipPlan] {
        &self.construction_plans
    }

    pub(in crate::ownership_checking::compilation_unit) fn index_named_drop_targets(
        rows: &[UnitDropFact],
    ) -> std::collections::BTreeSet<UnitSymbolId> {
        rows.iter()
            .filter_map(|row| match row.target() {
                UnitDropTarget::Named(symbol) => Some(symbol),
                _ => None,
            })
            .collect()
    }

    pub(in crate::ownership_checking) fn has_named_drop(&self, symbol: UnitSymbolId) -> bool {
        self.named_drop_targets.contains(&symbol)
    }

    /// 返回 source/control-flow 顺序稳定的 ASAP drop facts。
    #[must_use]
    pub fn drops(&self) -> &[UnitDropFact] {
        &self.drops
    }

    pub(in crate::ownership_checking) fn has_deferred_facts(&self) -> bool {
        !self.deferred.is_empty()
    }

    /// 返回源码/控制流顺序稳定的 `StaticSelf` Value receiver 条件析构事实。
    #[must_use]
    pub fn conditional_receiver_drops(&self) -> &[UnitConditionalReceiverDropFact] {
        &self.conditional_receiver_drops
    }

    /// 只在部分入边上移走的资源绑定（ADR-0053）；普通规划的产物中为空。
    #[must_use]
    pub const fn conditional_owners(&self) -> &UnitConditionalOwners {
        &self.conditional_owners
    }
}
