//! SPEC-0966（Guide 05 可信扩展声明）：调用侧候选。可见性复用名字阶段已解析的 import 绑定；
//! receiver 按规范化类型结构匹配，不做隐式转换、widening、子类型匹配或可空解包。
use super::*;
use crate::source::Span;

impl BodyChecker<'_> {
    /// 是否存在可见、receiver 匹配的可信扩展；供内建成员入口判断是否让位给普通解析。
    pub(in crate::type_checking::compilation_unit::bodies::checker) fn has_trusted_extension(
        &self,
        source: SourceUnitId,
        ty: UnitTypeId,
        name: Span,
    ) -> Result<bool, CompilationUnitTypeError> {
        Ok(!self
            .trusted_extension_candidates(source, ty, name)?
            .is_empty())
    }

    pub(super) fn trusted_extension_candidates(
        &self,
        source: SourceUnitId,
        ty: UnitTypeId,
        name: Span,
    ) -> Result<Vec<CallCandidate>, CompilationUnitTypeError> {
        let declarations = match self
            .names
            .value_lookup_hints()
            .iter()
            .find(|hint| hint.source_unit() == source && hint.span() == name)
            .map(|hint| hint.target())
        {
            Some(UnitReferenceTarget::Declaration(id)) => vec![*id],
            Some(UnitReferenceTarget::OverloadSet(ids)) => ids.clone(),
            _ => return Ok(Vec::new()),
        };
        let mut candidates = Vec::new();
        for declaration in declarations {
            let Some(callable) = self
                .signatures
                .declaration(declaration)
                .and_then(|d| d.callable())
            else {
                continue;
            };
            let Some(binding) = callable.trusted_extension() else {
                continue;
            };
            if binding.callable()
                != crate::type_checking::UnitCallableTarget::Declaration(declaration)
                || !self.trusted_receiver_matches(
                    binding.receiver_type(),
                    ty,
                    callable.type_parameters(),
                )
            {
                continue;
            }
            let mut candidate = CallCandidate::from_signature(declaration, callable);
            candidate.receiver = Some((binding.receiver_mode(), ty));
            candidates.push(candidate);
        }
        Ok(candidates)
    }

    /// 声明 receiver 与实际 receiver 结构一致：同一 intrinsic 构造器且元素逐项相同，
    /// 或元素位置是该扩展自身的类型参数（具体解由泛型推导统一完成）。
    fn trusted_receiver_matches(
        &self,
        template: UnitTypeId,
        actual: UnitTypeId,
        own_parameters: &[crate::type_checking::compilation_unit::bodies::UnitSymbolId],
    ) -> bool {
        if template == actual {
            return true;
        }
        let types = self.signatures.types();
        match (types.get(template), types.get(actual)) {
            (Some(UnitTypeKind::TypeParameter(symbol)), Some(_)) => own_parameters.contains(symbol),
            (
                Some(UnitTypeKind::Intrinsic {
                    constructor: declared,
                    arguments: declared_arguments,
                }),
                Some(UnitTypeKind::Intrinsic {
                    constructor: found,
                    arguments: found_arguments,
                }),
            ) => {
                declared == found
                    && declared_arguments.len() == found_arguments.len()
                    && declared_arguments
                        .iter()
                        .zip(found_arguments)
                        .all(|(d, f)| self.trusted_receiver_matches(*d, *f, own_parameters))
            }
            _ => false,
        }
    }

    /// 可信扩展的 receiver 模板参与泛型推导（与范围扩展同一入口）。
    pub(super) fn trusted_extension_receiver_types(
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
            .trusted_extension()?;
        Some((binding.receiver_type(), candidate.receiver?.1))
    }
}
