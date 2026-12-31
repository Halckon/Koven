//! 块内的 `borrow val` 只在该块可见。块提前离开时，跳转处已归还它的借用，构建器仍记着这个名字；
//! 忘掉它，后面路径上的 `?`、写入等检查才不会误以为借用还在。
use std::collections::BTreeSet;

use lang_frontend::name_resolution::UnitSymbolId;

use super::Builder;

impl Builder<'_, '_> {
    /// 当前可见的借用绑定。
    pub(super) fn lexical_borrows(&self) -> BTreeSet<UnitSymbolId> {
        self.borrowed
            .keys()
            .chain(self.result_source_loans.keys())
            .chain(self.range_views.keys())
            .copied()
            .collect()
    }

    /// 忘掉提前离开的块新引入的借用绑定。外层绑定留给兄弟路径和后续路径，由各自的出口归还
    /// （SPEC-0393）；这里不产生归还指令，漏还仍由 SSA 所有权校验拒绝。
    pub(super) fn forget_lexical_borrows(&mut self, outer: &BTreeSet<UnitSymbolId>) {
        self.borrowed.retain(|symbol, _| outer.contains(symbol));
        self.result_source_loans
            .retain(|symbol, _| outer.contains(symbol));
        self.range_views.retain(|symbol, _| outer.contains(symbol));
    }
}
