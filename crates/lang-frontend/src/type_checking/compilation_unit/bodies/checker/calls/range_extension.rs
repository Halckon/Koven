//! unit receiver 首片只筛选名称阶段收集的可见 canonical 声明。
use super::*;
use crate::type_checking::{IntrinsicTypeConstructor, RangeSourceKind};
impl BodyChecker<'_> {
    pub(super) fn range_extension_candidates(
        &self,
        ty: UnitTypeId,
        declarations: &[DeclarationId],
    ) -> Vec<CallCandidate> {
        let (kind, element) = match self.signatures.types().get(ty) {
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::List,
                arguments,
            }) if arguments.len() == 1 => (RangeSourceKind::List, arguments[0]),
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::View,
                arguments,
            }) if arguments.len() == 1 => (RangeSourceKind::View, arguments[0]),
            _ => return Vec::new(),
        };
        let mut candidates = Vec::new();
        for &declaration in declarations {
            let Some(callable) = self
                .signatures
                .declaration(declaration)
                .and_then(|d| d.callable())
            else {
                continue;
            };
            let Some(binding) = callable.range_extension() else {
                continue;
            };
            if binding.callable()
                != crate::type_checking::UnitCallableTarget::Declaration(declaration)
                || binding.source_kind() != kind
                || !(matches!(
                    self.signatures.types().get(binding.element_type()),
                    Some(UnitTypeKind::TypeParameter(_))
                ) || binding.element_type() == element)
            {
                continue;
            }
            let mut candidate = CallCandidate::from_signature(declaration, callable);
            candidate.receiver = Some((binding.receiver_mode(), ty));
            candidates.push(candidate);
        }
        candidates
    }
    pub(super) fn range_extension_receiver_types(
        &self,
        candidate: &CallCandidate,
    ) -> Option<(UnitTypeId, UnitTypeId)> {
        let UnitCallTarget::Declaration(declaration) = candidate.target else {
            return None;
        };
        let binding = self
            .signatures
            .declaration(declaration)?
            .callable()?
            .range_extension()?;
        Some((binding.receiver_type(), candidate.receiver?.1))
    }
}
