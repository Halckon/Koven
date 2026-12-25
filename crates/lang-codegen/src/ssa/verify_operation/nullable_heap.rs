//! Shared borrow widening of an owner to the nullable form that shares its layout.
use crate::ssa::model::{LoanKind, Module, SsaTypeId, SsaTypeKind};

/// A plain heap owner and its nullable handle use the same pointer slot; a sequential
/// container and its niche nullable differ only in whether the data pointer may be null.
pub(super) fn shared_nullable_heap_widening(
    module: &Module,
    source_kind: LoanKind,
    actual: SsaTypeId,
    expected: SsaTypeId,
) -> bool {
    source_kind == LoanKind::Shared
        && match module.type_kind(expected) {
            Some(SsaTypeKind::NullableHandle { inner }) => {
                *inner == actual
                    && matches!(
                        module.type_kind(actual),
                        Some(SsaTypeKind::HeapOwner { boxed: false, .. })
                    )
            }
            Some(SsaTypeKind::InlineNullable { inner, niche: true }) => {
                *inner == actual
                    && matches!(
                        module.type_kind(actual),
                        Some(SsaTypeKind::SequentialContainer { .. })
                    )
            }
            _ => false,
        }
}

#[cfg(test)]
#[test]
fn nullable_heap_shared_widening_rejects_wrong_inner_and_exclusive_source() {
    let mut program = crate::ssa::model::Program::default();
    let module = program.add_module("nullable-heap-borrow-contract");
    let module = program.module_mut(module).unwrap();
    let original = module.declare_heap_owner("Original").unwrap();
    let other = module.declare_heap_owner("Other").unwrap();
    let boxed = module.declare_box_owner("Boxed").unwrap();
    let nullable = module.add_nullable_handle_type(original).unwrap();
    let wrong = module.add_nullable_handle_type(other).unwrap();
    let boxed_nullable = module.add_nullable_handle_type(boxed).unwrap();
    assert!(shared_nullable_heap_widening(
        module,
        LoanKind::Shared,
        original,
        nullable
    ));
    assert!(!shared_nullable_heap_widening(
        module,
        LoanKind::Shared,
        original,
        wrong
    ));
    assert!(!shared_nullable_heap_widening(
        module,
        LoanKind::Exclusive,
        original,
        nullable
    ));
    assert!(!shared_nullable_heap_widening(
        module,
        LoanKind::Shared,
        boxed,
        boxed_nullable
    ));
}
