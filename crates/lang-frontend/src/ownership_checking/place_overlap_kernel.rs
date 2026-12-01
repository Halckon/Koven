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

/// Ordered logical projections, including explicit exhaustion.
#[derive(PartialEq, Eq)]
#[repr(u8)]
enum ProjectionStep<'a, T> {
    End,
    Field(&'a T),
    Element(ElementIndexIdentity),
}

/// Allocation-free view of the split field-then-element projection list.
pub(super) struct LegacyProjectionSteps<'a, T> {
    fields: core::slice::Iter<'a, T>,
    elements: core::slice::Iter<'a, ElementIndexIdentity>,
}

impl<'a, T> LegacyProjectionSteps<'a, T> {
    fn next_step(&mut self) -> ProjectionStep<'a, T> {
        // An explicit end tag avoids a wide enum niche in Option<ProjectionStep>,
        // which the pinned Kani backend cannot encode.
        if let Some(field) = self.fields.next() {
            ProjectionStep::Field(field)
        } else if let Some(element) = self.elements.next() {
            ProjectionStep::Element(*element)
        } else {
            ProjectionStep::End
        }
    }
}

/// Adapt existing split storage without changing its ordering or allocating.
pub(super) fn legacy_projection_steps<'a, T>(
    fields: &'a [T],
    elements: &'a [ElementIndexIdentity],
) -> LegacyProjectionSteps<'a, T> {
    LegacyProjectionSteps {
        fields: fields.iter(),
        elements: elements.iter(),
    }
}

#[cfg(any(test, kani))]
pub(super) fn same_ordered_projection<'a, T: Eq>(
    mut left: LegacyProjectionSteps<'a, T>,
    mut right: LegacyProjectionSteps<'a, T>,
) -> bool {
    loop {
        let a = left.next_step();
        let b = right.next_step();
        if a != b {
            return false;
        }
        if matches!(a, ProjectionStep::End) {
            return true;
        }
    }
}

pub(super) fn ordered_places_overlap<'a, T: Eq>(
    left_root: &T,
    mut left_steps: LegacyProjectionSteps<'a, T>,
    right_root: &T,
    mut right_steps: LegacyProjectionSteps<'a, T>,
) -> bool {
    if left_root != right_root {
        return false;
    }
    loop {
        match (left_steps.next_step(), right_steps.next_step()) {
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
            // Equal paths and strict prefixes overlap. Different projection
            // domains also do not supply a proof of disjointness.
            _ => return true,
        }
    }
}
