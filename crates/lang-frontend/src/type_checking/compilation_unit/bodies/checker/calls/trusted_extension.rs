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
            if binding.is_property()
                || binding.callable()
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

    /// 扩展属性读取（`receiver.name`，无 `()`）：成员优先之后查找可见、receiver 匹配的扩展属性，
    /// 多个同时匹配时报 L0124，唯一匹配时登记为 0 参 Borrow receiver 调用描述符。
    pub(in crate::type_checking::compilation_unit::bodies::checker) fn check_trusted_extension_property(
        &mut self,
        source: SourceUnitId,
        expression: crate::ast::ExpressionId,
        receiver: crate::ast::ExpressionId,
        receiver_type: UnitTypeId,
        name: Span,
    ) -> Result<Option<UnitTypeId>, CompilationUnitTypeError> {
        let declarations = match self
            .names
            .value_lookup_hints()
            .iter()
            .find(|hint| hint.source_unit() == source && hint.span() == name)
            .map(|hint| hint.target())
        {
            Some(UnitReferenceTarget::Declaration(id)) => vec![*id],
            Some(UnitReferenceTarget::OverloadSet(ids)) => ids.clone(),
            _ => return Ok(None),
        };
        let mut matched = Vec::new();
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
            if !binding.is_property()
                || binding.callable()
                    != crate::type_checking::UnitCallableTarget::Declaration(declaration)
                || !self.trusted_receiver_matches(
                    binding.receiver_type(),
                    receiver_type,
                    callable.type_parameters(),
                )
            {
                continue;
            }
            matched.push((declaration, callable.clone(), binding));
        }
        if matched.is_empty() {
            return Ok(None);
        }
        if matched.len() > 1 {
            let code = crate::diagnostic::codes::catalog()?
                .resolve(crate::diagnostic::codes::AMBIGUOUS_CALL)?;
            let mut diagnostic = crate::diagnostic::Diagnostic::new(
                self.sources,
                crate::diagnostic::Severity::Error,
                code,
                "ambiguous extension property access",
                name,
            )?;
            for (_, callable, _) in &matched {
                diagnostic.add_label(
                    self.sources,
                    callable.name_span(),
                    "candidate extension property declared here",
                )?;
            }
            self.diagnostics.push(diagnostic);
            return Ok(Some(self.error_type()));
        }
        let (declaration, callable, binding) = matched.pop().unwrap();
        let mut substitutions = std::collections::BTreeMap::new();
        self.collect_trusted_receiver_substitutions(
            binding.receiver_type(),
            receiver_type,
            callable.type_parameters(),
            &mut substitutions,
        );
        let type_arguments = callable
            .type_parameters()
            .iter()
            .map(|param| {
                substitutions
                    .get(param)
                    .copied()
                    .unwrap_or_else(|| self.error_type())
            })
            .collect::<Vec<_>>();
        let return_type = if substitutions.is_empty() {
            callable.return_type()
        } else {
            self.substitute_type(callable.return_type(), &substitutions)?
        };
        let receiver_id = crate::type_checking::UnitExpressionId::new(source, receiver);
        let category = self.expression_category(source, receiver);
        self.parts
            .calls
            .push(crate::type_checking::UnitCallDescriptor {
                expression: crate::type_checking::UnitExpressionId::new(source, expression),
                instance: crate::type_checking::UnitCallableInstanceKey {
                    target: UnitCallTarget::Declaration(declaration),
                    type_arguments,
                },
                return_type,
                result_source: crate::type_checking::CallableResultSource::Owned,
                range_construction: None,
                text_primitive: None,
                channel_primitive: None,
                display_requirement: false,
                receiver: Some(crate::type_checking::UnitCallReceiverDescriptor {
                    origin: crate::type_checking::UnitCallReceiverOrigin::Expression(receiver_id),
                    mode: binding.receiver_mode(),
                    category,
                    ty: receiver_type,
                    qualified_super: false,
                }),
                arguments: Vec::new(),
                aborts: false,
                prints_line: false,
            });
        Ok(Some(return_type))
    }

    fn collect_trusted_receiver_substitutions(
        &self,
        template: UnitTypeId,
        actual: UnitTypeId,
        own_parameters: &[crate::type_checking::compilation_unit::bodies::UnitSymbolId],
        substitutions: &mut std::collections::BTreeMap<
            crate::type_checking::compilation_unit::bodies::UnitSymbolId,
            UnitTypeId,
        >,
    ) {
        let types = self.signatures.types();
        match (types.get(template), types.get(actual)) {
            (Some(UnitTypeKind::TypeParameter(symbol)), Some(_))
                if own_parameters.contains(symbol) =>
            {
                substitutions.entry(*symbol).or_insert(actual);
            }
            (
                Some(UnitTypeKind::Intrinsic {
                    constructor: declared,
                    arguments: declared_arguments,
                }),
                Some(UnitTypeKind::Intrinsic {
                    constructor: found,
                    arguments: found_arguments,
                }),
            ) if declared == found && declared_arguments.len() == found_arguments.len() => {
                for (d, f) in declared_arguments.iter().zip(found_arguments) {
                    self.collect_trusted_receiver_substitutions(
                        *d,
                        *f,
                        own_parameters,
                        substitutions,
                    );
                }
            }
            _ => {}
        }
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
