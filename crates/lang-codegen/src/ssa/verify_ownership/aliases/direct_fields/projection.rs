//! 借用沿用来源路径的规则。
use super::*;

#[cfg(test)]
mod tests;

/// 再借用指向同一存储，沿用原路径。借用内部的元素、键值、子字段与借用结果只触及该借用覆盖的
/// 存储，因此沿用所属字段，与同一对象的兄弟字段仍不相交；元素下标不再适用于更内层。
pub(super) fn projected_paths(
    operation: &Operation,
    paths: &BTreeMap<EntityId, BTreeSet<Path>>,
) -> BTreeSet<Path> {
    let (source, inside) = match operation {
        Operation::BorrowBegin { place, .. } => (EntityId::Place(*place), false),
        Operation::SharedReborrow { source } => (EntityId::Loan(*source), false),
        Operation::ContainerElementPlace {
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
        | Operation::SharedTaggedPayloadLoan { base: source, .. } => {
            (EntityId::Loan(*source), true)
        }
        _ => return [Path::Unknown].into(),
    };
    inherited(&paths[&source], inside)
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
        inherited(&paths[&EntityId::Loan(source)], true),
    ))
}

fn inherited(paths: &BTreeSet<Path>, inside: bool) -> BTreeSet<Path> {
    paths
        .iter()
        .map(|path| match path {
            Path::Field(..) => *path,
            Path::Element(..) if !inside => *path,
            _ => Path::Unknown,
        })
        .collect()
}
