use super::*;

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
    lang_codegen_kernel::text_op_contract::string_from_scalar_allowed(
        kind,
        single_value_result(results).is_some_and(|ty| is_string_owner(module, ty)),
    )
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
