//! Pure direct-field / element-index disjointness and negated constant index folding.

/// Normalized direct storage path for field or sequential-element alias disambiguation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DirectPath {
    /// Unknown or non-direct storage path.
    Unknown,
    /// Direct heap payload root `(root_id, owner_type_id)`.
    Payload {
        /// Storage root entity ordinal.
        root: usize,
        /// Semantic owner type ordinal.
        ty: usize,
    },
    /// Direct owned heap field `(root_id, owner_type_id, field_index)`.
    Field {
        /// Storage root entity ordinal.
        root: usize,
        /// Semantic owner type ordinal.
        ty: usize,
        /// Field ordinal within the payload aggregate.
        field: usize,
    },
    /// Sequential container element at a constant signed index `(container_type_id, index)`.
    Element {
        /// Semantic sequential container type ordinal.
        ty: usize,
        /// Constant signed element index.
        index: i32,
    },
}

/// Returns true iff two singleton sequential-element paths prove disjoint slots.
pub const fn paths_disjoint_elements(left: DirectPath, right: DirectPath) -> bool {
    match (left, right) {
        (DirectPath::Element { ty: ta, index: ia }, DirectPath::Element { ty: tb, index: ib }) => {
            ta == tb && ia != ib
        }
        _ => false,
    }
}

/// Returns true iff two singleton direct paths prove disjoint fields or elements.
pub const fn paths_disjoint(left: DirectPath, right: DirectPath) -> bool {
    match (left, right) {
        (
            DirectPath::Field {
                root: a,
                ty: ta,
                field: fa,
            },
            DirectPath::Field {
                root: b,
                ty: tb,
                field: fb,
            },
        ) => a == b && ta == tb && fa != fb,
        _ => paths_disjoint_elements(left, right),
    }
}

/// Returns true iff a singleton path proves disjointness from a receiver's `(root, ty, field)`.
pub const fn path_disjoint_from_receiver_field(
    path: DirectPath,
    root: usize,
    ty: usize,
    field: usize,
) -> bool {
    match path {
        DirectPath::Field {
            root: other_root,
            ty: other_ty,
            field: other_field,
        } => other_root == root && other_ty == ty && other_field != field,
        _ => false,
    }
}

/// Folds an `i32` constant index through zero or more checked unary negations.
///
/// Rejects `i32::MIN` whenever at least one negation was encountered (`has_negation`),
/// because negating `i32::MIN` would take the overflow edge even under an even count.
pub const fn fold_negated_i32_index(value: i32, has_negation: bool, negate: bool) -> Option<i32> {
    if has_negation && value == i32::MIN {
        None
    } else if negate {
        value.checked_neg()
    } else {
        Some(value)
    }
}
