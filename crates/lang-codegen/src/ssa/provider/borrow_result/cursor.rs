//! `borrow var` 游标及其别名的预检分流（SPEC-1381）。
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        BorrowBindingFact, BorrowBindingStorage, UnitLoanTarget, UnitPreflightFacts,
    },
    type_checking::UnitExpressionId,
};

/// 游标，或沿父绑定追溯到游标、直接借自既有存储的别名。整函数控制流边界只适用于旧路径；
/// 它们由所有权细化层归根并核对形状，不能归根时在那里报告未支持。
pub(super) fn walks(
    owned: &dyn UnitPreflightFacts,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
) -> bool {
    let bindings = owned.borrow_results().bindings();
    let mut current = fact;
    loop {
        if current.is_cursor() {
            return true;
        }
        if current.source_loan().is_some()
            || current.storage() != BorrowBindingStorage::BorrowedStorage
        {
            return false;
        }
        // 父绑定总是先于子绑定建立，所以追溯必然终止。
        let Some(row) = current.parent().and_then(|parent| {
            bindings
                .binary_search_by_key(&parent, |binding| binding.binding())
                .ok()
        }) else {
            return false;
        };
        current = &bindings[row];
    }
}
