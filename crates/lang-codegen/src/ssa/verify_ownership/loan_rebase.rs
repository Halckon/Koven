//! 归根再借用（SPEC-1381）：把投影得到的共享 loan 改挂到它所在的外层共享 loan。
//!
//! 沿堆字段前进的只读游标每轮都从旧 loan 投影出新 loan。旧 loan 是新 loan 的父级，不能先结束；回边之后
//! 游标的来源还会包含它自己的后代。归根让新 loan 只依赖 `root`，之后可以按子到父的次序结束旧链。
//!
//! 可靠性来自派生检查与父级登记：`source` 的每条派生链都经过 `root`，且只经过同一棵独占存储内的投影；
//! `root` 又不能先于结果结束。所以结果存活期间链上的存储不会被改写、移动或释放，冲突由仍活跃的 `root` 报出。
//! 结果的别名根仍取自 `source`，供只看别名、不看 `root` 是否活跃的分析使用（例如闭包逃逸）。
use super::*;
use crate::ssa::model::Instruction;
mod call_projection;
pub(super) use call_projection::projection_calls;
pub(in crate::ssa) use call_projection::projection_returns;

/// 共享再借用类操作的统一入口：归根，以及原有的 `SharedReborrow`。
pub(super) fn apply(
    function: &Function,
    instruction: &Instruction,
    reborrows: &ReborrowDependencies,
    state: &BlockState,
    errors: &mut Vec<VerifyError>,
) {
    let Operation::SharedLoanRebase { root, source } = instruction.operation else {
        return receiver_field_exchange::shared_reborrow(
            function,
            instruction,
            reborrows,
            state,
            errors,
        );
    };
    let kind = if let Some(loan) = [root, source]
        .into_iter()
        .find(|loan| !state.loans.contains(loan))
    {
        VerifyErrorKind::LoanInactive { loan }
    } else if !reborrows.projects_within(function, source, root) {
        VerifyErrorKind::OperationContract {
            reason: "loan rebase requires a shared projection derived from its root loan",
        }
    } else {
        return;
    };
    errors.push(error(
        kind,
        VerifyLocation::Instruction(instruction.id),
        &instruction.origin,
    ));
}

impl ReborrowDependencies {
    /// `source` 的全部来源（含分支与回边的并集）是否都沿受支持的投影到达 `root`。
    ///
    /// `root` 须有唯一来源。块参数的首次进入总带来一个循环外的来源，所以两轮中各自建立的根不会被当成
    /// 同一个。没有父级、经过其他投影或停在别处的链一律拒绝。
    fn projects_within(&self, function: &Function, source: LoanId, root: LoanId) -> bool {
        let Some(root) = self.unique_origin(root) else {
            return false;
        };
        let mut pending = vec![source];
        let mut visited = BTreeSet::new();
        while let Some(loan) = pending.pop() {
            if !visited.insert(loan) {
                continue;
            }
            let Some(origins) = self.flows.origins.get(&loan).filter(|set| !set.is_empty()) else {
                return false;
            };
            for origin in origins.iter().filter(|origin| **origin != root) {
                let Some(parent) = self.parent_by_child.get(origin) else {
                    return false;
                };
                if !is_owned_projection(function, *origin)
                    && !self.projected_borrow_calls.contains(origin)
                {
                    return false;
                }
                pending.push(*parent);
            }
        }
        true
    }
}

/// 结果与父 loan 处于同一棵独占存储内的投影。调用例外单独由真实 callee 的全部返回边证明。
fn is_owned_projection(function: &Function, loan: LoanId) -> bool {
    match function
        .entity(EntityId::Loan(loan))
        .expect("loan must exist")
        .definition
    {
        // 只有可空 loan 的非空视图是带父级的块参数。
        Definition::BlockParameter { .. } => true,
        Definition::InstructionResult { instruction, .. } => matches!(
            function
                .instruction(instruction)
                .expect("definition instruction must exist")
                .operation,
            Operation::SharedReborrow { .. }
                | Operation::SharedFieldLoan { .. }
                | Operation::SharedHeapFieldLoan { .. }
                | Operation::SharedLoanRebase { .. }
        ),
    }
}
