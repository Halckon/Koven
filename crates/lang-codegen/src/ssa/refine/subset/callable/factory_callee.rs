//! SPEC-1562：直接调用另一次调用交付的函数值，如 `add(1)(2)`、`c.make()(x)`。
//!
//! 被调用者先于实参求值一次，登记为自有临时值；正常返回后由 `CallReturn` 的析构事实释放，
//! 实参提前离开时由该次跳转的事实释放。这里只核对这些事实的位置，不限制工厂或实参的形状。
use super::*;
use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};

impl Checker<'_, '_> {
    pub(super) fn returned_callable_callee(
        &mut self,
        call: UnitExpressionId,
        callee: ExpressionId,
    ) -> bool {
        let factory = self.ungrouped(callee);
        if !self.callable_value_expr(factory) || self.callable_ssa_type(factory).is_none() {
            return false;
        }
        // 前端以书写的被调用者（含括号）标识这个临时值。
        let owner = self.id(callee);
        let drops = self.inputs.owned.drops();
        let rows: Vec<_> = match self.inputs.drop_index {
            Some(index) => index
                .factory_temporary_rows(owner, drops)
                .iter()
                .map(|&row| drops[row])
                .collect(),
            None => drops
                .iter()
                .copied()
                .filter(|drop| drop.target() == UnitDropTarget::Temporary(owner))
                .collect(),
        };
        let mut returns = 0;
        for drop in rows {
            match drop.point() {
                UnitDropPoint::CallReturn(at) if at == call => returns += 1,
                UnitDropPoint::ControlTransfer(transfer) => {
                    self.scoped_transfer_drops.insert((transfer, owner), drop);
                }
                _ => return false,
            }
        }
        let completes = self.inputs.owned.call_may_dispatch(call) != Some(false)
            && self
                .expression_type_of(call)
                .is_some_and(|ty| !self.nothing(ty));
        returns == usize::from(completes)
    }
}
