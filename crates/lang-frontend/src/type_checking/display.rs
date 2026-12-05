//! Display's built-in witnesses and the canonical nominal interface identity.
use crate::name_resolution::{DeclarationId, ValidatedCompilationUnitNames};

use super::{
    BuiltinType, CompilationUnitTypes, Copyability, NominalKind, UnitCallableTarget,
    UnitDisplayTarget, UnitTypeId, UnitTypeKind, UnitTypeTable,
};

pub(super) fn builtin_witness(ty: BuiltinType) -> bool {
    matches!(
        ty,
        BuiltinType::Byte
            | BuiltinType::Short
            | BuiltinType::Int
            | BuiltinType::Long
            | BuiltinType::UByte
            | BuiltinType::UShort
            | BuiltinType::UInt
            | BuiltinType::ULong
            | BuiltinType::Float
            | BuiltinType::Double
            | BuiltinType::Boolean
            | BuiltinType::Char
            | BuiltinType::String
    )
}

pub(super) fn is_interface(
    types: &UnitTypeTable,
    ty: UnitTypeId,
    display: Option<DeclarationId>,
) -> bool {
    matches!(types.get(ty), Some(UnitTypeKind::Nominal { declaration, arguments })
        if arguments.is_empty() && Some(*declaration) == display)
}

/// Display witness for the concrete error type of an authenticated standard Result entry.
/// The tag comes from the standard declaration's case order, independently of its spelling at use sites.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProcessResultDisplay {
    /// Dispatch target selected by the trusted Display contract.
    pub target: UnitDisplayTarget,
    /// Concrete type of the Err payload, before lowering to the native ABI.
    pub error: UnitTypeId,
    /// Discriminant of the error variant in the tagged representation.
    pub err_variant: usize,
}

impl CompilationUnitTypes {
    /// Looks up the trusted built-in `Result<Unit, E>` and its concrete Display witness.
    #[must_use]
    pub fn process_result_display(
        &self,
        names: &ValidatedCompilationUnitNames,
        returned: UnitTypeId,
    ) -> Option<ProcessResultDisplay> {
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.types().get(returned)?
        else {
            return None;
        };
        let [success, error] = arguments.as_slice() else {
            return None;
        };
        if Some(*declaration) != names.builtin_result_declaration()
            || self.types().get(*success) != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return None;
        }
        let cases = self
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .enum_cases();
        let err_variant = cases.iter().position(|case| case.name() == "Err")?;
        let target = self.concrete_display_target(names, *error)?;
        Some(ProcessResultDisplay {
            target,
            error: *error,
            err_variant,
        })
    }

    /// Select the process formatter root for a direct non-generic class or enum.
    #[must_use]
    pub fn direct_process_display_requirement(
        &self,
        result: ProcessResultDisplay,
    ) -> Option<UnitCallableTarget> {
        let UnitDisplayTarget::Requirement(requirement) = result.target else {
            return None;
        };
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.types().get(result.error)?
        else {
            return None;
        };
        let kind = self
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .kind();
        let supported = kind == NominalKind::Class
            || (kind == NominalKind::EnumClass
                && matches!(
                    self.copyability(result.error),
                    Copyability::Copyable | Copyability::MoveOnly
                ));
        if !arguments.is_empty()
            || !supported
            || self.signatures().delegations().iter().any(|plan| {
                plan.owner() == *declaration
                    && plan
                        .forwarders()
                        .iter()
                        .any(|forwarder| forwarder.requirement() == requirement)
            })
        {
            return None;
        }
        Some(requirement)
    }

    /// Resolve the canonical Display target for an already-typed concrete receiver.
    #[must_use]
    pub fn concrete_display_target(
        &self,
        names: &ValidatedCompilationUnitNames,
        receiver: UnitTypeId,
    ) -> Option<UnitDisplayTarget> {
        let declaration = names.names().builtin_display_declaration();
        match self.types().get(receiver)? {
            UnitTypeKind::Builtin(builtin) => {
                builtin_witness(*builtin).then_some(UnitDisplayTarget::Builtin(*builtin))
            }
            UnitTypeKind::EnumCase { root, .. } => self.concrete_display_target(names, *root),
            UnitTypeKind::Nominal {
                declaration: receiver,
                ..
            } => {
                let receiver = self.signatures().declaration(*receiver)?.nominal()?;
                // Display has no type arguments, so its identity is unaffected by receiver substitution.
                if !is_interface(self.types(), receiver.ty(), declaration)
                    && !receiver
                        .interfaces()
                        .iter()
                        .any(|&interface| is_interface(self.types(), interface, declaration))
                {
                    return None;
                }
                let interface = self.signatures().declaration(declaration?)?.nominal()?;
                interface
                    .members()
                    .iter()
                    .find(|member| member.name() == "toString")
                    .map(|member| UnitDisplayTarget::Requirement(member.target()))
            }
            _ => None,
        }
    }
}
