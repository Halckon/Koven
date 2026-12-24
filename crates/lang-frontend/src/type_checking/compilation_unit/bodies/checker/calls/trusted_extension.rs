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

    /// 已由 import 或同 package 绑定的声明，加上内建环境 `koven.builtin` 中的同名声明；
    /// 是否为 receiver 匹配的可信扩展由调用方继续过滤。
    fn visible_extension_declarations(
        &self,
        source: SourceUnitId,
        name: Span,
    ) -> Result<Vec<DeclarationId>, CompilationUnitTypeError> {
        let mut declarations = match self
            .names
            .value_lookup_hints()
            .iter()
            .find(|hint| hint.source_unit() == source && hint.span() == name)
            .map(|hint| hint.target())
        {
            Some(UnitReferenceTarget::Declaration(id)) => vec![*id],
            Some(UnitReferenceTarget::OverloadSet(ids)) => ids.clone(),
            _ => Vec::new(),
        };
        let name = self.sources.slice(name).map_err(TypeCheckingError::from)?;
        for id in &self.indexes.builtin_members {
            if self.names.index().declarations()[id.index()].name() == name
                && !declarations.contains(id)
            {
                declarations.push(*id);
            }
        }
        Ok(declarations)
    }

    pub(super) fn trusted_extension_candidates(
        &self,
        source: SourceUnitId,
        ty: UnitTypeId,
        name: Span,
    ) -> Result<Vec<CallCandidate>, CompilationUnitTypeError> {
        let declarations = self.visible_extension_declarations(source, name)?;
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

    /// 扩展属性读取（`receiver.name` 或 `receiver?.name`，无 `()`）：成员优先之后查找可见、
    /// receiver 匹配的扩展属性，复用扩展函数的统一泛型推导与约束检查以在歧义判定前排除冲突候选；
    /// 多个同时匹配时报 L0124，唯一匹配时登记为 0 参 Borrow receiver 调用描述符。
    pub(in crate::type_checking::compilation_unit::bodies::checker) fn check_trusted_extension_property(
        &mut self,
        source: SourceUnitId,
        expression: crate::ast::ExpressionId,
        receiver: crate::ast::ExpressionId,
        receiver_type: UnitTypeId,
        name: Span,
        safe: bool,
    ) -> Result<Option<UnitTypeId>, CompilationUnitTypeError> {
        let effective_receiver_type = if safe {
            match self.signatures.types().get(receiver_type) {
                Some(UnitTypeKind::Nullable(inner)) => *inner,
                _ => receiver_type,
            }
        } else {
            receiver_type
        };
        let declarations = self.visible_extension_declarations(source, name)?;
        let mut matched = Vec::new();
        let mut non_inference_failures = Vec::new();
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
                    effective_receiver_type,
                    callable.type_parameters(),
                )
            {
                continue;
            }
            let name_span = callable.name_span();
            let receiver_mode = binding.receiver_mode();
            let mut candidate = CallCandidate::from_signature(declaration, callable);
            candidate.receiver = Some((receiver_mode, effective_receiver_type));
            match self.instantiate_source_candidate(
                source,
                candidate,
                &[],
                &[],
                &[],
                (&[], &[]),
                name,
            )? {
                Ok(instantiated) => {
                    matched.push((declaration, name_span, receiver_mode, instantiated.call));
                }
                Err(super::generic::UnitInstantiationFailure::Inference { .. }) => {}
                Err(failure) => non_inference_failures.push(failure),
            }
        }
        if matched.is_empty() {
            if let [failure] = non_inference_failures.as_slice() {
                self.emit_unit_instantiation_failure(*failure)?;
                return Ok(Some(self.error_type()));
            }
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
            for (_, name_span, _, _) in &matched {
                diagnostic.add_label(
                    self.sources,
                    *name_span,
                    "candidate extension property declared here",
                )?;
            }
            self.diagnostics.push(diagnostic);
            return Ok(Some(self.error_type()));
        }
        let (declaration, _, receiver_mode, instantiated) = matched.pop().unwrap();
        let getter_return_type = instantiated.return_type;
        let receiver_id = crate::type_checking::UnitExpressionId::new(source, receiver);
        let category = self.expression_category(source, receiver);
        self.parts
            .calls
            .push(crate::type_checking::UnitCallDescriptor {
                expression: crate::type_checking::UnitExpressionId::new(source, expression),
                instance: crate::type_checking::UnitCallableInstanceKey {
                    target: UnitCallTarget::Declaration(declaration),
                    type_arguments: instantiated.instance_arguments,
                },
                return_type: getter_return_type,
                result_source: crate::type_checking::CallableResultSource::Owned,
                range_construction: None,
                text_primitive: None,
                channel_primitive: None,
                display_requirement: false,
                receiver: Some(crate::type_checking::UnitCallReceiverDescriptor {
                    origin: crate::type_checking::UnitCallReceiverOrigin::Expression(receiver_id),
                    mode: receiver_mode,
                    category,
                    ty: effective_receiver_type,
                    qualified_super: false,
                }),
                arguments: Vec::new(),
                aborts: false,
                prints_line: false,
            });
        let result_type = if safe {
            match self.signatures.types().get(getter_return_type) {
                Some(UnitTypeKind::Nullable(_)) => getter_return_type,
                _ => self
                    .signatures
                    .types_mut()
                    .intern(UnitTypeKind::Nullable(getter_return_type)),
            }
        } else {
            getter_return_type
        };
        Ok(Some(result_type))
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
