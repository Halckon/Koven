// 仅在隔离副本内追加到 checker/calls/trusted_extension.rs。复用泛型实例化与调用登记。
impl crate::type_checking::CompilationUnitSignatures {
    /// 三个阶段共用同一声明身份，用户的同名函数和其他受信扩展都不匹配。
    pub fn e02_private_read(
        &self,
        names: &crate::name_resolution::CompilationUnitNames,
        target: UnitCallTarget,
    ) -> Option<&UnitCallableSignature> {
        let UnitCallTarget::Declaration(id) = target else {
            return None;
        };
        let declaration = names.index().declarations().get(id.index())?;
        let source = names
            .index()
            .source_units()
            .get(declaration.source_unit().index())?;
        let callable = self.declaration(id)?.callable()?;
        let binding = callable.trusted_extension()?;
        let [index] = callable.parameters() else {
            return None;
        };
        (callable.name() == "e02Read"
            && callable.visibility() == crate::name_resolution::DeclarationVisibility::Private
            && callable.has_body()
            && callable.type_parameters().len() == 1
            && binding.callable() == UnitCallableTarget::Declaration(id)
            && binding.source() == callable.name_span().source_id()
            && binding.source() == source.source_id()
            && source.key().logical_path()?.as_str() == "koven/algorithms/transforms.ko"
            && !binding.is_property()
            && binding.receiver_mode() == ParameterMode::Borrow
            && index.mode() == ParameterMode::Value
            && self.types().builtin(BuiltinType::Int) == Some(index.ty())
            && callable.result_source() == crate::type_checking::CallableResultSource::Owned)
            .then_some(callable)
    }
}

impl BodyChecker<'_> {
    pub(in crate::type_checking::compilation_unit::bodies::checker) fn e02_lookup(
        &mut self,
        expression: UnitExpressionId,
        callee: ExpressionId,
        arguments: &[CallArgument],
        receiver: UnitTypeId,
        element: UnitTypeId,
        result: UnitTypeId,
        span: Span,
    ) -> Result<(), CompilationUnitTypeError> {
        let candidates = self
            .names
            .index()
            .declarations()
            .iter()
            .filter(|d| d.name() == "e02Read")
            .filter_map(|d| {
                let callable = self
                    .signatures
                    .e02_private_read(self.names, UnitCallTarget::Declaration(d.id()))?;
                self.trusted_receiver_matches(
                    callable.trusted_extension()?.receiver_type(),
                    receiver,
                    callable.type_parameters(),
                )
                .then(|| CallCandidate::from_signature(d.id(), callable))
            })
            .collect::<Vec<_>>();
        let [mut candidate] = candidates
            .try_into()
            .map_err(|_| CompilationUnitTypeError::MissingDeclarationSymbol)?;
        candidate.receiver = Some((ParameterMode::Borrow, receiver));
        let instantiated = self
            .instantiate_source_candidate(
                expression.source_unit(),
                candidate,
                &[0],
                arguments,
                &[None],
                (&[], &[]),
                span,
            )?
            .map_err(|_| CompilationUnitTypeError::MissingDeclarationSymbol)?;
        if instantiated.call.instance_arguments != [element]
            || instantiated.call.return_type != result
        {
            return Err(CompilationUnitTypeError::MissingDeclarationSymbol);
        }
        self.record_call(
            expression.source_unit(),
            expression.expression(),
            callee,
            arguments,
            &instantiated.call,
            &[0],
        );
        Ok(())
    }
}
