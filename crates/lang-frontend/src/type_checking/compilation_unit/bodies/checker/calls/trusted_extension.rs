//! SPEC-0966（Guide 05 可信扩展声明）：调用侧候选。可见扩展由名字阶段按成员名收集，此处按
//! receiver 类型淘汰；receiver 按规范化类型结构匹配，不做隐式转换、widening、子类型匹配或可空解包。
use super::*;
use crate::name_resolution::UnitSymbolId;

impl BodyChecker<'_> {
    /// 是否存在可见、receiver 匹配的可信扩展；供内建成员入口判断是否让位给普通解析。
    pub(in crate::type_checking::compilation_unit::bodies::checker) fn has_extension(
        &self,
        source: SourceUnitId,
        ty: UnitTypeId,
        name: Span,
    ) -> Result<bool, CompilationUnitTypeError> {
        Ok(!self.extension_candidates(source, ty, name)?.is_empty())
    }

    /// 按优先级返回成员名可见的扩展：内建只读成员（`koven.builtin`，无需 import）、显式来源、wildcard 来源。
    /// 各层互不混合，因此 `import koven.builtin.*` 之类的重复来源不会制造歧义。
    fn extension_tiers(
        &self,
        source: SourceUnitId,
        name: Span,
    ) -> Result<[Vec<DeclarationId>; 3], CompilationUnitTypeError> {
        let spelling = self.sources.slice(name).map_err(TypeCheckingError::from)?;
        let declarations = self.names.index().declarations();
        let builtin = self
            .indexes
            .builtin_members
            .iter()
            .copied()
            .filter(|id| declarations[id.index()].name() == spelling)
            .collect();
        let [explicit, wildcard] = self
            .names
            .extension_lookup(source, name)
            .map_or([&[][..]; 2], |lookup| lookup.tiers())
            .map(<[DeclarationId]>::to_vec);
        Ok([builtin, explicit, wildcard])
    }

    /// 可见扩展先按 receiver 类型淘汰；匹配者中有同 package 或 exact import 来源时不看 wildcard，
    /// 其余候选一起进入普通 overload 选择。
    pub(super) fn extension_candidates(
        &self,
        source: SourceUnitId,
        ty: UnitTypeId,
        name: Span,
    ) -> Result<Vec<CallCandidate>, CompilationUnitTypeError> {
        for declarations in self.extension_tiers(source, name)? {
            let mut candidates = self.range_extension_candidates(ty, &declarations);
            candidates.extend(self.trusted_extension_candidates(ty, &declarations));
            if !candidates.is_empty() {
                return Ok(candidates);
            }
        }
        Ok(Vec::new())
    }

    fn trusted_extension_candidates(
        &self,
        ty: UnitTypeId,
        declarations: &[DeclarationId],
    ) -> Vec<CallCandidate> {
        let mut candidates = Vec::new();
        for &declaration in declarations {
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
                    &mut BTreeMap::new(),
                )
            {
                continue;
            }
            let mut candidate = CallCandidate::from_signature(declaration, callable);
            candidate.receiver = Some((binding.receiver_mode(), ty));
            candidates.push(candidate);
        }
        candidates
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
        let tiers = self.extension_tiers(source, name)?;
        let mut matched = Vec::new();
        let mut non_inference_failures = Vec::new();
        for declarations in tiers {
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
                        &mut BTreeMap::new(),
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
            // 与扩展函数相同：本层已有 receiver 匹配者时，后一层来源不再参与；同层候选须全部看完。
            if !(matched.is_empty() && non_inference_failures.is_empty()) {
                break;
            }
        }
        if matched.is_empty() {
            if let [failure] = non_inference_failures.as_slice() {
                self.emit_unit_instantiation_failure(failure.clone())?;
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
    /// 或元素位置是该扩展自身的类型参数（同一参数的各处解须一致，否则不匹配的显式来源会错误地
    /// 压住 wildcard 来源；bound 与最终解仍由泛型推导统一完成）。
    fn trusted_receiver_matches(
        &self,
        template: UnitTypeId,
        actual: UnitTypeId,
        own_parameters: &[UnitSymbolId],
        solved: &mut BTreeMap<UnitSymbolId, UnitTypeId>,
    ) -> bool {
        if template == actual {
            return true;
        }
        let types = self.signatures.types();
        match (types.get(template), types.get(actual)) {
            (Some(UnitTypeKind::TypeParameter(symbol)), Some(_)) => {
                own_parameters.contains(symbol)
                    && *solved.entry(*symbol).or_insert(actual) == actual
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
            ) => {
                declared == found
                    && declared_arguments.len() == found_arguments.len()
                    && declared_arguments
                        .iter()
                        .zip(found_arguments)
                        .all(|(d, f)| self.trusted_receiver_matches(*d, *f, own_parameters, solved))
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
