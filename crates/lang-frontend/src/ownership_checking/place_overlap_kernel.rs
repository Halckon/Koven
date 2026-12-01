use super::ElementIndexIdentity;

/// 判断两个顺序容器逻辑索引是否可能指向同一元素。
#[must_use]
pub(super) const fn element_index_may_alias(
    left: ElementIndexIdentity,
    right: ElementIndexIdentity,
) -> bool {
    !matches!(
        (left, right),
        (ElementIndexIdentity::Known(l), ElementIndexIdentity::Known(r)) if l != r
    )
}

/// 只有在尚未进入逻辑元素索引路径时，才允许继续追加字段投影。
#[must_use]
pub(super) const fn can_push_field(elements_len: usize) -> bool {
    elements_len == 0
}

/// 判断两个由 `(root, fields, elements)` 组成的逻辑 place 是否可能重叠。
///
/// Split-path F6 kernel for Single and legacy parity, without heap allocation.
#[must_use]
pub(super) fn places_overlap<T: Eq>(
    left_root: &T,
    left_fields: &[T],
    left_elements: &[ElementIndexIdentity],
    right_root: &T,
    right_fields: &[T],
    right_elements: &[ElementIndexIdentity],
) -> bool {
    if left_root != right_root {
        return false;
    }
    let shared_fields = left_fields.len().min(right_fields.len());
    let mut index = 0;
    while index < shared_fields {
        if left_fields[index] != right_fields[index] {
            return false;
        }
        index += 1;
    }
    if left_fields.len() != right_fields.len() {
        return true;
    }
    let shared_elements = left_elements.len().min(right_elements.len());
    let mut element_index = 0;
    while element_index < shared_elements {
        if !element_index_may_alias(left_elements[element_index], right_elements[element_index]) {
            return false;
        }
        element_index += 1;
    }
    true
}

/// Ordered logical projections; a field symbol remains source-qualified in Unit.
#[derive(PartialEq, Eq)]
pub(super) enum ProjectionStep<'a, T> {
    Field(&'a T),
    Element(ElementIndexIdentity),
}

/// Adapt existing split storage without changing its ordering or allocating.
pub(super) fn legacy_projection_steps<'a, T>(
    fields: &'a [T],
    elements: &'a [ElementIndexIdentity],
) -> impl Iterator<Item = ProjectionStep<'a, T>> {
    fields
        .iter()
        .map(ProjectionStep::Field)
        .chain(elements.iter().copied().map(ProjectionStep::Element))
}

pub(super) fn ordered_places_overlap<'a, T: Eq + 'a>(
    left_root: &T,
    left_steps: impl Iterator<Item = ProjectionStep<'a, T>>,
    right_root: &T,
    right_steps: impl Iterator<Item = ProjectionStep<'a, T>>,
) -> bool {
    if left_root != right_root {
        return false;
    }
    for (left, right) in left_steps.zip(right_steps) {
        match (left, right) {
            (ProjectionStep::Field(left), ProjectionStep::Field(right)) => {
                if left != right {
                    return false;
                }
            }
            (ProjectionStep::Element(left), ProjectionStep::Element(right)) => {
                if !element_index_may_alias(left, right) {
                    return false;
                }
            }
            // Different projection domains do not provide a disjointness
            // proof. For split paths, this is exactly the strict field-prefix
            // case where the shorter field path already entered its elements.
            _ => return true,
        }
    }
    // Equal paths and a strict prefix both permit aliasing.
    true
}
