//! 借用沿用来源路径的规则。
use super::*;

#[cfg(test)]
mod tests;

/// 再借用指向同一存储，沿用原路径。借用内部的元素、键值、子字段与借用结果只触及该借用覆盖的
/// 存储，因此沿用所属字段或最外层元素：两个位置的外层元素不相交时，其内部也不相交；同一元素
/// 之内的位置下标相同，不会判为不相交。更内层容器自己的下标从不参与比较。
pub(super) fn projected_paths(
    operation: &Operation,
    paths: &BTreeMap<EntityId, BTreeSet<Path>>,
) -> BTreeSet<Path> {
    let source = match operation {
        Operation::BorrowBegin { place, .. } => EntityId::Place(*place),
        Operation::SharedReborrow { source }
        | Operation::ContainerElementPlace {
            owner: EntityId::Loan(source),
            ..
        }
        | Operation::BorrowCall { source, .. }
        | Operation::MapRequireValue { source, .. }
        | Operation::MapIterationKeyLoan { source, .. }
        | Operation::MapIterationValueLoan { source, .. }
        | Operation::SharedFieldLoan { base: source, .. }
        | Operation::SharedHeapFieldLoan { base: source, .. }
        | Operation::ExclusiveHeapFieldLoan { base: source, .. }
        | Operation::SharedTaggedPayloadLoan { base: source, .. } => EntityId::Loan(*source),
        _ => return [Path::Unknown].into(),
    };
    inherited(&paths[&source])
}

/// 判空后的视图只触及可空来源内部的存储。
pub(super) fn view_paths(
    block: &crate::ssa::model::Block,
    paths: &BTreeMap<EntityId, BTreeSet<Path>>,
) -> Option<(EntityId, BTreeSet<Path>)> {
    let TerminatorKind::NullableLoanBranch { source, view, .. } = block.terminator.as_ref()?.kind
    else {
        return None;
    };
    Some((
        EntityId::Loan(view),
        inherited(&paths[&EntityId::Loan(source)]),
    ))
}

fn inherited(paths: &BTreeSet<Path>) -> BTreeSet<Path> {
    paths
        .iter()
        .map(|path| match path {
            Path::Field(..) | Path::Element(..) => *path,
            _ => Path::Unknown,
        })
        .collect()
}
