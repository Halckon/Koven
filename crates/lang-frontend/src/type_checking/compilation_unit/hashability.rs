//! Shared signature and body admission for natively supported Hashable types.

use std::collections::BTreeSet;

use crate::{
    name_resolution::{DeclarationId, UnitSymbolId},
    type_checking::{Capability, NominalKind},
};

use super::{
    CompilationUnitSignatures, UnitNominalSignature, UnitTypeId, UnitTypeKind,
    UnitTypeParameterBound, UnitTypeTable,
};

impl CompilationUnitSignatures {
    /// 是否具有当前支持的 Hashable 能力或该能力的显式类型参数约束。
    #[must_use]
    pub fn satisfies_hashable_bound(&self, ty: UnitTypeId) -> bool {
        is_hashable_type(
            self.types(),
            ty,
            |declaration| self.declaration(declaration)?.nominal(),
            |symbol| {
                self.type_parameter(symbol).is_some_and(|parameter| {
                    parameter.bound() == UnitTypeParameterBound::Capability(Capability::Hashable)
                })
            },
        )
    }
}

pub(super) fn is_hashable_type<'a>(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    nominal: impl Fn(DeclarationId) -> Option<&'a UnitNominalSignature>,
    has_bound: impl Fn(UnitSymbolId) -> bool,
) -> bool {
    match types.get(ty) {
        Some(UnitTypeKind::Builtin(builtin)) => return builtin.has_hashable_implementation(),
        Some(UnitTypeKind::TypeParameter(parameter)) => return has_bound(*parameter),
        _ => {}
    }

    let mut fields = vec![ty];
    let mut seen = BTreeSet::new();
    while let Some(field) = fields.pop() {
        if !seen.insert(field) {
            continue;
        }
        match types.get(field) {
            Some(UnitTypeKind::Builtin(builtin)) if builtin.has_hashable_implementation() => {}
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) if arguments.is_empty() => {
                let Some(descriptor) = nominal(*declaration) else {
                    return false;
                };
                if descriptor.kind() != NominalKind::ValueClass
                    || !descriptor.type_parameters().is_empty()
                {
                    return false;
                }
                // Inline layout validation independently rejects cycles among these fields.
                fields.extend(descriptor.fields().iter().map(|field| field.ty()));
            }
            _ => return false,
        }
    }
    true
}
