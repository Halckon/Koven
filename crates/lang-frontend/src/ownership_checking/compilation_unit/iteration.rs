//! 同轮 unit provider 的共享能力、hidden owner 与严格有序退出。
use super::{UnitDropFact, UnitDropPoint, UnitLoanTarget, UnitOwnershipBindingDescriptor};
use crate::{
    name_resolution::UnitSymbolId,
    ownership_checking::NamedRangeLoopTransfer,
    type_checking::{UnitExpressionId, UnitSequentialIterationDescriptor, UnitStatementId},
};

impl super::CompilationUnitOwnership {
    /// 完整provider事实，错误或Deferred时为空，不意味着native已支持。
    #[must_use]
    pub fn iterations(&self) -> &[UnitIterationOwnershipPlan] {
        &self.iterations
    }

    /// source-qualified查询同轮已检查的provider。
    #[must_use]
    pub fn iteration(&self, statement: UnitStatementId) -> Option<&UnitIterationOwnershipPlan> {
        self.iterations
            .iter()
            .find(|plan| plan.descriptor().statement() == statement)
    }

    /// 一个控制点的完整清理序列。消费一次，不再独立执行同点普通或conditional receiver drops。
    #[must_use]
    pub fn iteration_cleanup_at(
        &self,
        point: UnitDropPoint,
    ) -> Option<&[UnitIterationCleanupAction]> {
        self.iterations
            .iter()
            .flat_map(|plan| plan.exits())
            .chain(self.map_iterations.iter().flat_map(|plan| plan.exits()))
            .find(|exit| exit.point() == point)
            .map(UnitIterationExitPlan::actions)
    }
}

/// 借用 provider 的原 source 能力，或数值 provider 已复制快照的 Owned 分类。
/// 来源身份与 provider 分派由 source_kind 区分；快照不建立 shared access。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitIterationSourceAccess {
    /// 借用 provider 的 owned place，或数值 provider 的 owned 值快照。
    Owned,
    /// 复用或shared-reborrow既有Borrow能力。
    Shared,
    /// Inout能力上建立shared reborrow，不能升级为独占element。
    Exclusive,
    /// 表达式结果成为延寿的hidden owner。
    Temporary,
}

/// 一个真实可达的退出边；Abort不产生此事实。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitIterationExitKind {
    /// 完成本轮并保留provider。
    Fallthrough,
    /// 最近loop的continue。
    Continue(UnitExpressionId),
    /// 最近loop的break。
    Break(UnitExpressionId),
    /// 最近callable的return，operand已先交付。
    Return(UnitExpressionId),
    /// 独立的HasNext=false边，包括零轮。
    Exhaustion,
}

/// 按列表顺序执行；同一点多个provider共享同一退出序列，消费一次。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnitIterationCleanupAction {
    /// 控制转移放弃的同步call前缀，必须先结束实参loan再结束element/provider。
    EndCallLoan(super::UnitLoanFact),
    /// 已求值member receiver的loan在放弃call时先结束。
    EndReceiverLoan(super::UnitReceiverOwnershipFact),
    /// 结束本轮局部closure的shared capture，随后才能结束其element来源。
    EndCaptureLoan {
        /// 被清理的closure形成身份。
        closure: UnitExpressionId,
        /// 已验证的capture来源。
        source: super::UnitClosureCaptureSource,
    },
    /// 复用同一owner/drop identity，不得再从普通drops重复执行。
    Drop(UnitDropFact),
    /// 按本序列位置实例化StaticSelf receiver；具体MoveOnly执行析构，Copyable跳过。
    DropConditionalReceiver(super::UnitConditionalReceiverDropFact),
    /// 结束具名binding及其投影借用。
    EndBinding {
        /// 所属provider。
        statement: UnitStatementId,
        /// 本轮具名element/component。
        symbol: UnitSymbolId,
    },
    /// 结束当前element access，不析构element。
    EndElement(UnitStatementId),
    /// 关闭无分配provider。
    FinishProvider(UnitStatementId),
    /// 结束本层source loan；外部Borrow能力仍属caller。
    EndSource(UnitStatementId),
}

/// 一个退出点的完整顺序；内外provider在return点共享这份序列。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitIterationExitPlan {
    pub(super) kind: UnitIterationExitKind,
    pub(super) point: UnitDropPoint,
    pub(super) actions: Vec<UnitIterationCleanupAction>,
}
impl UnitIterationExitPlan {
    /// 退出控制流种类。
    #[must_use]
    pub const fn kind(&self) -> UnitIterationExitKind {
        self.kind
    }
    /// 普通drop和iteration cleanup共同的执行点。
    #[must_use]
    pub const fn point(&self) -> UnitDropPoint {
        self.point
    }
    /// 该执行点的完整清理序列；不可重排或重复消费。
    #[must_use]
    pub fn actions(&self) -> &[UnitIterationCleanupAction] {
        &self.actions
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FreshLocalBorrow {
    pub(super) binding: UnitSymbolId,
    pub(super) initializer: UnitExpressionId,
    pub(super) owner: UnitSymbolId,
    pub(super) control: Option<UnitExpressionId>,
    pub(super) terminal: Option<FreshLocalTerminal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FreshLocalTerminal {
    pub(super) jump: UnitExpressionId,
    pub(super) early: UnitExpressionId,
    pub(super) tail: UnitExpressionId,
}

/// One checked, source-qualified Boolean expression on the actual loop transfer edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NamedRangeTransferGuard {
    pub(super) control: UnitExpressionId,
    pub(super) condition: UnitExpressionId,
    pub(super) transfer: NamedRangeLoopTransfer<UnitExpressionId>,
}

/// 前端验证的provider生命周期；字段不可由消费者构造或修改。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitIterationOwnershipPlan {
    pub(super) descriptor: UnitSequentialIterationDescriptor,
    pub(super) source: crate::ownership_checking::IterationSource<UnitLoanTarget, UnitExpressionId>,
    // Same-round producer identity behind transparent source groups; never a public guess.
    pub(super) range_source_call: Option<UnitExpressionId>,
    pub(super) fresh_local_borrow: Option<FreshLocalBorrow>,
    pub(super) named_range_transfer_guard: Option<NamedRangeTransferGuard>,
    pub(super) source_access: UnitIterationSourceAccess,
    pub(super) bindings: Vec<UnitOwnershipBindingDescriptor>,
    pub(super) exits: Vec<UnitIterationExitPlan>,
}
impl UnitIterationOwnershipPlan {
    pub(in crate::ownership_checking) fn named_range_transfer_guard(
        &self,
    ) -> Option<(
        UnitExpressionId,
        UnitExpressionId,
        NamedRangeLoopTransfer<UnitExpressionId>,
    )> {
        self.named_range_transfer_guard
            .map(|guard| (guard.control, guard.condition, guard.transfer))
    }

    pub(in crate::ownership_checking) fn fresh_local_binding(&self) -> Option<UnitSymbolId> {
        self.fresh_local_borrow.map(|fact| fact.binding)
    }
    /// Exact same-body Shared result whose lexical end precedes the element end.
    pub fn permits_fresh_local_borrow(
        &self,
        binding: UnitSymbolId,
        initializer: UnitExpressionId,
        origin: &UnitLoanTarget,
    ) -> bool {
        matches!(origin, UnitLoanTarget::Place(place) if place.is_root()
            && self.fresh_local_borrow.is_some_and(|fact| fact.binding == binding
                && fact.initializer == initializer && fact.owner == place.root()))
    }

    /// The at-most-one authenticated guard in this fresh lexical borrow's body.
    pub fn fresh_local_borrow_guard(
        &self,
        binding: UnitSymbolId,
        initializer: UnitExpressionId,
        origin: &UnitLoanTarget,
    ) -> Option<UnitExpressionId> {
        self.permits_fresh_local_borrow(binding, initializer, origin)
            .then_some(self.fresh_local_borrow?.control)
            .flatten()
    }
    /// The exact bare Return and its disjoint early/normal owner-consumption calls.
    pub fn fresh_local_borrow_terminal(
        &self,
        binding: UnitSymbolId,
        initializer: UnitExpressionId,
        origin: &UnitLoanTarget,
    ) -> Option<(UnitExpressionId, UnitExpressionId, UnitExpressionId)> {
        if !self.permits_fresh_local_borrow(binding, initializer, origin) {
            return None;
        }
        let terminal = self.fresh_local_borrow?.terminal?;
        Some((terminal.jump, terminal.early, terminal.tail))
    }
    /// 同轮Phase 2 descriptor。
    #[must_use]
    pub const fn descriptor(&self) -> &UnitSequentialIterationDescriptor {
        &self.descriptor
    }
    /// source的稳定owner/place身份。
    #[must_use]
    pub const fn source(&self) -> Option<&UnitLoanTarget> {
        self.source.borrowed()
    }
    /// Exact borrowed source or owned value snapshot identity.
    #[must_use]
    pub fn source_kind(
        &self,
    ) -> &crate::ownership_checking::IterationSource<UnitLoanTarget, UnitExpressionId> {
        &self.source
    }
    /// source原有能力，不改变provider Shared交付。
    #[must_use]
    pub const fn source_access(&self) -> UnitIterationSourceAccess {
        self.source_access
    }
    /// 每个具名element/component的Shared binding。
    #[must_use]
    pub fn bindings(&self) -> &[UnitOwnershipBindingDescriptor] {
        &self.bindings
    }
    /// 正常与显式跳转的完整计划，Abort没有出口。
    #[must_use]
    pub fn exits(&self) -> &[UnitIterationExitPlan] {
        &self.exits
    }
}
