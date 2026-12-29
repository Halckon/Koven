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

/// SPEC-1525：带独立存在位的 `T?` 与 `T` 布局不同。LLVM 在栈上放一份带存在位的位拷贝，
/// 结果仍是来源的再借用；拷贝不拥有载荷，因此不析构。
pub(super) fn shared_tagged_nullable_widening(
    module: &Module,
    source_kind: LoanKind,
    actual: SsaTypeId,
    expected: SsaTypeId,
) -> bool {
    source_kind == LoanKind::Shared
        && module.tagged_nullable_payload(expected) == Some(actual)
        && matches!(
            module.type_kind(actual),
            Some(
                SsaTypeKind::Aggregate { .. }
                    | SsaTypeKind::TaggedUnion { .. }
                    | SsaTypeKind::MapContainer { .. }
            )
        )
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

#[cfg(test)]
#[test]
fn tagged_nullable_widening_requires_the_exact_payload_and_a_shared_source() {
    let mut program = crate::ssa::model::Program::default();
    let module = program.add_module("tagged-nullable-borrow-contract");
    let module = program.module_mut(module).unwrap();
    let string = module.add_string_owner_type();
    let value = module
        .add_aggregate_type("Value".to_owned(), vec![string])
        .unwrap();
    let other = module
        .add_aggregate_type("Other".to_owned(), vec![string, string])
        .unwrap();
    let nullable = module.add_inline_nullable_type(value).unwrap();
    let nullable_string = module.add_inline_nullable_type(string).unwrap();
    assert!(shared_tagged_nullable_widening(
        module,
        LoanKind::Shared,
        value,
        nullable
    ));
    assert!(!shared_tagged_nullable_widening(
        module,
        LoanKind::Shared,
        other,
        nullable
    ));
    assert!(!shared_tagged_nullable_widening(
        module,
        LoanKind::Exclusive,
        value,
        nullable
    ));
    // `String?` 以空指针表示空值，与 `String` 同布局，走原有视图。
    assert!(!shared_tagged_nullable_widening(
        module,
        LoanKind::Shared,
        string,
        nullable_string
    ));
}
