use super::*;
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

pub(super) fn string_literal_contract(
    module: &Module,
    string: SsaTypeId,
    bytes: &[u8],
    results: &[EntityType],
) -> bool {
    lang_codegen_kernel::text_op_contract::string_literal_contract_holds(
        is_string_owner(module, string),
        bytes.len() as u64,
        lang_frontend::type_checking::MAX_STRING_BYTE_LENGTH,
        std::str::from_utf8(bytes).is_ok(),
        single_value_result(results) == Some(string),
    )
}

pub(super) fn string_from_scalar_contract(
    module: &Module,
    function: &Function,
    scalar: ValueId,
    results: &[EntityType],
) -> bool {
    let kind = match value_type(function, scalar).and_then(|ty| module.type_kind(ty)) {
        Some(SsaTypeKind::Boolean) => {
            lang_codegen_kernel::text_op_contract::StringScalarSourceKind::Boolean
        }
        Some(SsaTypeKind::Char) => {
            lang_codegen_kernel::text_op_contract::StringScalarSourceKind::Char
        }
        Some(SsaTypeKind::Integer { bits: 8, .. }) => {
            lang_codegen_kernel::text_op_contract::StringScalarSourceKind::IntWidth8
        }
        Some(SsaTypeKind::Integer { bits: 16, .. }) => {
            lang_codegen_kernel::text_op_contract::StringScalarSourceKind::IntWidth16
        }
        Some(SsaTypeKind::Integer { bits: 32, .. }) => {
            lang_codegen_kernel::text_op_contract::StringScalarSourceKind::IntWidth32
        }
        Some(SsaTypeKind::Integer { bits: 64, .. }) => {
            lang_codegen_kernel::text_op_contract::StringScalarSourceKind::IntWidth64
        }
        Some(SsaTypeKind::Float32) => {
            lang_codegen_kernel::text_op_contract::StringScalarSourceKind::Float32
        }
        Some(SsaTypeKind::Float64) => {
            lang_codegen_kernel::text_op_contract::StringScalarSourceKind::Float64
        }
        _ => lang_codegen_kernel::text_op_contract::StringScalarSourceKind::Other,
    };
    let result_is_string =
        single_value_result(results).is_some_and(|ty| is_string_owner(module, ty));
    lang_codegen_kernel::text_op_contract::string_from_scalar_allowed(kind, result_is_string)
        // 刷新分支：浮点显示（Guide v0.59 起）。内核合同的标量来源尚无浮点，待后继对齐 Spec 扩入内核。
        || (result_is_string
            && value_type(function, scalar).is_some_and(|ty| {
                matches!(
                    module.type_kind(ty),
                    Some(SsaTypeKind::Float32 | SsaTypeKind::Float64)
                )
            }))
}

pub(super) fn string_binary_contract(
    module: &Module,
    function: &Function,
    left: EntityId,
    right: EntityId,
    results: &[EntityType],
    returns_boolean: bool,
) -> bool {
    let left_ty = string_view_type(module, function, left, returns_boolean);
    let operands_valid_and_matching =
        left_ty.is_some() && string_view_type(module, function, right, returns_boolean) == left_ty;
    lang_codegen_kernel::text_op_contract::string_binary_result_allowed(
        operands_valid_and_matching,
        returns_boolean,
        single_value_result(results).is_some_and(|ty| is_boolean(module, ty)),
        single_value_result(results) == left_ty,
    )
}

/// SPEC-0962：String 排序只接受同型非空 String view 与 `<`/`<=`/`>`/`>=`，结果为 Boolean。
pub(super) fn string_order_contract(
    module: &Module,
    function: &Function,
    operator: ComparisonOperator,
    left: EntityId,
    right: EntityId,
    results: &[EntityType],
) -> bool {
    let left_ty = string_view_type(module, function, left, false);
    !matches!(
        operator,
        ComparisonOperator::Equal | ComparisonOperator::NotEqual
    ) && left_ty.is_some()
        && string_view_type(module, function, right, false) == left_ty
        && single_value_result(results).is_some_and(|ty| is_boolean(module, ty))
}

/// Both operands are loans of the same `Box<T>` or sequential container; result Boolean.
/// An Inout parameter is read through its exclusive loan, which the operation never writes.
pub(super) fn structural_equal_contract(
    module: &Module,
    function: &Function,
    loans: [crate::ssa::model::LoanId; 2],
    results: &[EntityType],
) -> bool {
    let [left, right] = loans.map(|loan| match entity_type(function, EntityId::Loan(loan)) {
        EntityType::Loan { target, .. } => Some(target),
        _ => None,
    });
    left == right
        && left.is_some_and(|owner| {
            (module.box_payload(owner).is_some() || module.sequential_container(owner).is_some())
                && supports_structural_equality(module, owner)
        })
        && single_value_result(results).is_some_and(|ty| is_boolean(module, ty))
}

/// 存储类型及其全部成员都能按 Guide 03 判等，与 LLVM 的 `build_key_equal` 覆盖范围一致。
/// 普通 class、`Rc`、Map、函数值与宿主句柄没有判等。递归布局的每个类型只检查一次。
fn supports_structural_equality(module: &Module, owner: SsaTypeId) -> bool {
    let mut members = vec![owner];
    let mut seen = BTreeSet::new();
    while let Some(ty) = members.pop() {
        if !seen.insert(ty) {
            continue;
        }
        if let Some((inner, _)) = module.nullable_map_key_payload(ty) {
            members.push(inner);
            continue;
        }
        match module.type_kind(ty) {
            Some(
                SsaTypeKind::Unit
                | SsaTypeKind::Boolean
                | SsaTypeKind::Char
                | SsaTypeKind::Integer { .. }
                | SsaTypeKind::Float32
                | SsaTypeKind::Float64
                | SsaTypeKind::StringOwner,
            ) => {}
            Some(SsaTypeKind::NullableHandle { inner }) => members.push(*inner),
            Some(SsaTypeKind::HeapOwner {
                payload: Some(payload),
                boxed: true,
                ..
            }) => members.push(*payload),
            Some(SsaTypeKind::SequentialContainer { element, .. }) => members.push(*element),
            Some(SsaTypeKind::Aggregate { fields, .. }) => members.extend(fields),
            Some(SsaTypeKind::TaggedUnion { variants, .. }) => members.extend(variants),
            _ => return false,
        }
    }
    true
}

fn string_view_type(
    module: &Module,
    function: &Function,
    operand: EntityId,
    allow_nullable: bool,
) -> Option<SsaTypeId> {
    let entity = entity_type(function, operand);
    let role = match entity {
        EntityType::Value(_) => lang_codegen_kernel::text_op_contract::StringOperandRole::Value,
        EntityType::Loan {
            kind: LoanKind::Shared,
            ..
        } => lang_codegen_kernel::text_op_contract::StringOperandRole::SharedLoan,
        EntityType::Loan {
            kind: LoanKind::Exclusive,
            ..
        } => lang_codegen_kernel::text_op_contract::StringOperandRole::ExclusiveLoan,
        EntityType::Place(_) => lang_codegen_kernel::text_op_contract::StringOperandRole::Place,
    };
    let ty = entity.semantic_type();
    let nullable_inner = module.nullable_string_payload(ty);
    if !lang_codegen_kernel::text_op_contract::string_view_operand_allowed(
        role,
        allow_nullable,
        nullable_inner.is_some(),
        is_string_owner(module, ty),
    ) {
        return None;
    }
    if allow_nullable && let Some(inner) = nullable_inner {
        Some(inner)
    } else {
        Some(ty)
    }
}
