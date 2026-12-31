use std::collections::{BTreeMap, BTreeSet};

use crate::{
    diagnostic::codes,
    name_resolution::{DeclarationId, SourceUnitId, UnitSymbolId},
    parser::{ClassifierDeclaration, Item, NameMarker, TypeParameter, TypeRef},
    type_checking::{
        BuiltinType, Capability, DeferredReason, IntrinsicTypeConstructor, NominalKind,
        TypeCheckingError, UnitTypeRefId,
    },
};

use super::{
    CompilationUnitTypeError, SignatureCollector, UnitFunctionParameterType, UnitTypeId,
    UnitTypeKind, UnitTypeParameterBound,
};

#[path = "members.rs"]
mod members;

#[path = "capabilities.rs"]
mod capabilities;

impl SignatureCollector<'_> {
    pub(super) fn has_unbound_external_head(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.types.get(ty),
            Some(UnitTypeKind::Deferred(DeferredReason::UnboundExternalType))
        )
    }

    pub(super) fn collect_direct_interfaces(
        &mut self,
        source: SourceUnitId,
        classifier: &ClassifierDeclaration,
        owner: DeclarationId,
    ) -> Result<Vec<UnitTypeId>, CompilationUnitTypeError> {
        let mut accepted = Vec::new();
        let mut first_by_declaration = BTreeMap::new();
        for entry in &classifier.supertypes {
            let ty = self.resolve_type_ref(source, entry.type_ref)?;
            if self.is_error(ty) || self.has_unbound_external_head(ty) {
                continue;
            }
            let span = self.inputs[source.index()]
                .ast()
                .type_refs()
                .get(entry.type_ref)
                .map_err(TypeCheckingError::from)?
                .span();
            let Some(target) = self.nominal_declaration(ty) else {
                self.emit(
                    codes::INVALID_SUPERTYPE,
                    "class-family supertype must be an interface",
                    span,
                )?;
                continue;
            };
            let Some(target_signature) = self.nominals.get(&target) else {
                return Err(CompilationUnitTypeError::MissingDeclarationSymbol);
            };
            if target_signature.kind() != NominalKind::Interface {
                let label = self.names.index().declarations()[target.index()].name_span();
                self.emit_with_label(
                    codes::INVALID_SUPERTYPE,
                    "class-family supertype must be an interface",
                    span,
                    label,
                    "non-interface type declared here",
                )?;
                continue;
            }
            if let Some(first) = first_by_declaration.insert(target, span) {
                self.emit_with_label(
                    codes::INVALID_SUPERTYPE,
                    "interface appears more than once in the direct supertype list",
                    span,
                    first,
                    "first interface instance appears here",
                )?;
                continue;
            }
            accepted.push(ty);
            self.interface_edge_spans.insert((owner, target), span);
        }
        Ok(accepted)
    }

    pub(super) fn collect_type_parameter_bounds(&mut self) -> Result<(), CompilationUnitTypeError> {
        for source_index in 0..self.inputs.len() {
            let source = self.names.source_units()[source_index].source_unit();
            let parameters = self.inputs[source_index]
                .ast()
                .items()
                .iter()
                .flat_map(|(_, node)| match node.payload() {
                    Item::Function {
                        type_parameters, ..
                    } => type_parameters.clone(),
                    Item::Classifier(classifier) => classifier.type_parameters.clone(),
                    _ => Vec::new(),
                })
                .collect::<Vec<_>>();
            for parameter in parameters {
                self.collect_type_parameter_bound(source, &parameter)?;
            }
        }
        Ok(())
    }

    fn collect_type_parameter_bound(
        &mut self,
        source: SourceUnitId,
        parameter: &TypeParameter,
    ) -> Result<(), CompilationUnitTypeError> {
        let Some(bound_ref) = parameter.bound else {
            return Ok(());
        };
        let Some(symbol) = self.marker_symbol(source, parameter.name) else {
            return Ok(());
        };
        let ty = self.resolve_type_ref(source, bound_ref)?;
        let bound = match self.types.get(ty) {
            Some(UnitTypeKind::Builtin(BuiltinType::Any)) => UnitTypeParameterBound::Any,
            Some(UnitTypeKind::Capability(capability)) => {
                UnitTypeParameterBound::Capability(*capability)
            }
            Some(UnitTypeKind::Nominal { declaration, .. })
                if self
                    .nominals
                    .get(declaration)
                    .is_some_and(|nominal| nominal.kind() == NominalKind::Interface) =>
            {
                UnitTypeParameterBound::Interface(ty)
            }
            Some(
                UnitTypeKind::Error | UnitTypeKind::Deferred(DeferredReason::UnboundExternalType),
            )
            | None => UnitTypeParameterBound::Error,
            _ => {
                let primary = self.inputs[source.index()]
                    .ast()
                    .type_refs()
                    .get(bound_ref)
                    .map_err(TypeCheckingError::from)?
                    .span();
                self.emit_with_label(
                    codes::INVALID_TYPE_BOUND,
                    "type parameter bound must be Any, an interface, or a compiler capability",
                    primary,
                    marker_span(parameter.name),
                    "type parameter declared here",
                )?;
                UnitTypeParameterBound::Error
            }
        };
        self.type_parameters
            .get_mut(&symbol)
            .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?
            .set_bound(bound);
        Ok(())
    }

    pub(super) fn check_interface_cycles(&mut self) -> Result<(), CompilationUnitTypeError> {
        loop {
            let Some((from, to)) = self.find_interface_cycle() else {
                return Ok(());
            };
            let primary = self.interface_edge_spans[&(from, to)];
            let label = self.names.index().declarations()[to.index()].name_span();
            self.emit_with_label(
                codes::INTERFACE_CYCLE,
                "interface inheritance forms a cycle",
                primary,
                label,
                "cycle reaches this interface again",
            )?;
            let retained = self.nominals[&from]
                .direct_interfaces()
                .iter()
                .copied()
                .filter(|ty| self.nominal_declaration(*ty) != Some(to))
                .collect();
            self.nominals
                .get_mut(&from)
                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?
                .set_direct_interfaces(retained);
            self.interface_edge_spans.remove(&(from, to));
        }
    }

    fn find_interface_cycle(&self) -> Option<(DeclarationId, DeclarationId)> {
        let mut colors = self
            .nominals
            .keys()
            .copied()
            .map(|id| (id, 0_u8))
            .collect::<BTreeMap<_, _>>();
        let roots = self
            .nominals
            .iter()
            .filter(|(_, nominal)| nominal.kind() == NominalKind::Interface)
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        for root in roots {
            if colors[&root] != 0 {
                continue;
            }
            colors.insert(root, 1);
            let mut stack = vec![(root, 0_usize)];
            while let Some((current, next)) = stack.last_mut() {
                let targets = self.direct_interface_targets(*current);
                if *next == targets.len() {
                    colors.insert(*current, 2);
                    stack.pop();
                    continue;
                }
                let from = *current;
                let target = targets[*next];
                *next += 1;
                match colors.get(&target).copied().unwrap_or_default() {
                    1 => return Some((from, target)),
                    0 => {
                        colors.insert(target, 1);
                        stack.push((target, 0));
                    }
                    _ => {}
                }
            }
        }
        None
    }

    pub(super) fn compute_interface_closures(&mut self) -> Result<(), CompilationUnitTypeError> {
        let mut visited = BTreeSet::new();
        let mut order = Vec::new();
        for root in self.nominals.keys().copied().collect::<Vec<_>>() {
            if visited.contains(&root) {
                continue;
            }
            let mut stack = vec![(root, false)];
            while let Some((current, expanded)) = stack.pop() {
                if expanded {
                    order.push(current);
                    continue;
                }
                if !visited.insert(current) {
                    continue;
                }
                stack.push((current, true));
                for target in self.direct_interface_targets(current).into_iter().rev() {
                    if !visited.contains(&target) {
                        stack.push((target, false));
                    }
                }
            }
        }
        for owner in order {
            let direct = self.nominals[&owner].direct_interfaces().to_vec();
            let mut accepted_direct = Vec::new();
            let mut closure = Vec::new();
            let mut first_by_declaration = BTreeMap::<DeclarationId, UnitTypeId>::new();
            for interface in direct {
                let Some(target) = self.nominal_declaration(interface) else {
                    continue;
                };
                let arguments = match self.types.get(interface) {
                    Some(UnitTypeKind::Nominal { arguments, .. }) => arguments.clone(),
                    _ => continue,
                };
                let target_signature = self.nominals[&target].clone();
                let substitutions = target_signature
                    .type_parameters()
                    .iter()
                    .copied()
                    .zip(arguments)
                    .collect::<BTreeMap<_, _>>();
                let mut branch = vec![interface];
                for inherited in target_signature.interfaces() {
                    let inherited = self.substitute_type(*inherited, &substitutions)?;
                    if !branch.contains(&inherited) {
                        branch.push(inherited);
                    }
                }
                let conflict = branch.iter().find_map(|instance| {
                    let declaration = self.nominal_declaration(*instance)?;
                    first_by_declaration
                        .get(&declaration)
                        .is_some_and(|accepted| *accepted != *instance)
                        .then_some(declaration)
                });
                if let Some(declaration) = conflict {
                    let primary = self.interface_edge_spans[&(owner, target)];
                    self.emit_with_label(
                        codes::INVALID_SUPERTYPE,
                        "interface is inherited with conflicting invariant type arguments",
                        primary,
                        self.names.index().declarations()[declaration.index()].name_span(),
                        "conflicting interface declared here",
                    )?;
                    self.interface_edge_spans.remove(&(owner, target));
                    continue;
                }
                accepted_direct.push(interface);
                for instance in branch {
                    let Some(declaration) = self.nominal_declaration(instance) else {
                        continue;
                    };
                    first_by_declaration.entry(declaration).or_insert(instance);
                    if !closure.contains(&instance) {
                        closure.push(instance);
                    }
                }
            }
            let nominal = self
                .nominals
                .get_mut(&owner)
                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
            nominal.set_direct_interfaces(accepted_direct);
            nominal.set_interfaces(closure);
        }
        self.check_member_interface_contracts()
    }

    pub(super) fn validate_type_argument_bounds(&mut self) -> Result<(), CompilationUnitTypeError> {
        for source_index in 0..self.inputs.len() {
            let source = self.names.source_units()[source_index].source_unit();
            let uses = self.inputs[source_index]
                .ast()
                .type_refs()
                .iter()
                .map(|(id, node)| (id, node.payload().clone()))
                .collect::<Vec<_>>();
            for (id, payload) in uses {
                let TypeRef::Qualified { segments, .. } = payload else {
                    continue;
                };
                let Some(segment) = segments.last() else {
                    continue;
                };
                let Some(mut ty) = self
                    .type_ref_types
                    .get(&UnitTypeRefId::new(source, id))
                    .copied()
                else {
                    continue;
                };
                if let Some(UnitTypeKind::Nullable(inner)) = self.types.get(ty) {
                    ty = *inner;
                }
                if let Some(UnitTypeKind::Intrinsic {
                    constructor:
                        constructor @ (IntrinsicTypeConstructor::Array
                        | IntrinsicTypeConstructor::List
                        | IntrinsicTypeConstructor::MutableList
                        | IntrinsicTypeConstructor::Rc),
                    arguments,
                }) = self.types.get(ty)
                    && let [element] = arguments.as_slice()
                    && let [element_ref] = segment.arguments.as_slice()
                    && self.storage_argument_has_no_value(*element)
                {
                    let span = self.inputs[source_index]
                        .ast()
                        .type_refs()
                        .get(*element_ref)
                        .map_err(TypeCheckingError::from)?
                        .span();
                    self.emit(
                        codes::INVALID_CONTAINER_ELEMENT,
                        if *constructor == IntrinsicTypeConstructor::Rc {
                            "Rc payload type is not structurally storable"
                        } else {
                            "sequential container element type is not structurally storable"
                        },
                        span,
                    )?;
                    // Preserve the signature's shape for overload recovery.
                    continue;
                }
                if let Some(UnitTypeKind::Intrinsic {
                    constructor:
                        IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap,
                    arguments,
                }) = self.types.get(ty)
                {
                    let [key, value] = arguments.as_slice() else {
                        continue;
                    };
                    let (key, value) = (*key, *value);
                    if !self.is_error(key)
                        && !self.has_unbound_external_head(key)
                        && !self.is_hashable_type(key)
                    {
                        let span = self.inputs[source_index]
                            .ast()
                            .type_refs()
                            .get(segment.arguments[0])
                            .map_err(TypeCheckingError::from)?
                            .span();
                        self.emit(
                            codes::HASHABLE_TYPE_ARGUMENT_BOUND,
                            "Map key type must be Hashable",
                            span,
                        )?;
                    }
                    if !self.is_error(value) && !self.map_value_is_storable(value) {
                        let span = self.inputs[source_index]
                            .ast()
                            .type_refs()
                            .get(segment.arguments[1])
                            .map_err(TypeCheckingError::from)?
                            .span();
                        self.emit(
                            codes::INVALID_CONTAINER_ELEMENT,
                            "container value type is not structurally storable",
                            span,
                        )?;
                    }
                    continue;
                }
                let Some(declaration) = self.nominal_declaration(ty) else {
                    continue;
                };
                let arguments = match self.types.get(ty) {
                    Some(UnitTypeKind::Nominal { arguments, .. }) => arguments.clone(),
                    _ => continue,
                };
                let nominal = self.nominals[&declaration].clone();
                let substitutions = nominal
                    .type_parameters()
                    .iter()
                    .copied()
                    .zip(arguments.iter().copied())
                    .collect::<BTreeMap<_, _>>();
                if let Some(required) = self.storage_requirements.required(declaration)
                    && let Some(index) = nominal.type_parameters().iter().zip(&arguments).position(
                        |(parameter, argument)| {
                            required.contains(parameter)
                                && self.storage_argument_has_no_value(*argument)
                        },
                    )
                {
                    let primary = self.inputs[source_index]
                        .ast()
                        .type_refs()
                        .get(segment.arguments[index])
                        .map_err(TypeCheckingError::from)?
                        .span();
                    self.emit(
                        codes::INVALID_CONTAINER_ELEMENT,
                        "type argument cannot satisfy instantiated storage requirements",
                        primary,
                    )?;
                }
                for (index, (parameter, argument)) in nominal
                    .type_parameters()
                    .iter()
                    .copied()
                    .zip(arguments)
                    .enumerate()
                {
                    let descriptor = self.type_parameters[&parameter];
                    match descriptor.bound() {
                        UnitTypeParameterBound::Interface(bound) => {
                            let bound = self.substitute_type(bound, &substitutions)?;
                            if !self.is_error(argument)
                                && !self.has_unbound_external_head(argument)
                                && !self.has_unbound_external_head(bound)
                                && !self.satisfies_interface(argument, bound)?
                            {
                                let primary = self.inputs[source_index]
                                    .ast()
                                    .type_refs()
                                    .get(segment.arguments[index])
                                    .map_err(TypeCheckingError::from)?
                                    .span();
                                let actual_interfaces = self.direct_interface_context(argument);
                                let [actual_name, expected_name] =
                                    crate::type_checking::compilation_unit::type_display::interface_bound_names(
                                        &self.types,
                                        self.names,
                                        argument,
                                        bound,
                                        &actual_interfaces,
                                        primary,
                                    );
                                let message = format!(
                                    "type argument {actual_name} does not satisfy interface bound {expected_name}"
                                );
                                self.emit_with_label(
                                    codes::TYPE_ARGUMENT_BOUND,
                                    &message,
                                    primary,
                                    self.unit_symbol_span(parameter)?,
                                    "interface bound declared here",
                                )?;
                            }
                        }
                        UnitTypeParameterBound::Any
                        | UnitTypeParameterBound::Capability(
                            Capability::Copyable
                            | Capability::Transferable
                            | Capability::Hashable
                            | Capability::Equatable
                            | Capability::Comparable,
                        )
                        | UnitTypeParameterBound::Error => {}
                    }
                }
            }
        }
        self.validate_capabilities_and_layout()
    }

    // Interface, carrier and inline layout checks own their diagnostics.
    // A nested intrinsic argument is checked at its own TypeRef.
    fn storage_argument_has_no_value(&self, ty: UnitTypeId) -> bool {
        match self.types.get(ty) {
            Some(UnitTypeKind::Builtin(BuiltinType::Any | BuiltinType::Nothing))
            | Some(UnitTypeKind::Capability(_)) => true,
            Some(
                UnitTypeKind::Nullable(inner)
                | UnitTypeKind::EnumCase { root: inner, .. }
                | UnitTypeKind::StaticSelf(inner),
            ) => self.storage_argument_has_no_value(*inner),
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) => {
                self.nominals
                    .get(declaration)
                    .is_some_and(|nominal| nominal.kind() != NominalKind::Interface)
                    && self
                        .storage_requirements
                        .representation_arguments(*declaration, arguments)
                        .any(|argument| self.storage_argument_has_no_value(argument))
            }
            _ => false,
        }
    }

    fn map_value_is_storable(&self, ty: UnitTypeId) -> bool {
        if crate::type_checking::range_type_uses::unit_contains_range(&self.types, ty) {
            return false;
        }
        match self.types.get(ty) {
            Some(UnitTypeKind::Builtin(BuiltinType::Any | BuiltinType::Nothing)) => false,
            Some(
                UnitTypeKind::Builtin(_)
                | UnitTypeKind::Function { .. }
                | UnitTypeKind::Intrinsic { .. }
                | UnitTypeKind::TypeParameter(_)
                | UnitTypeKind::Deferred(DeferredReason::UnboundExternalType),
            ) => true,
            Some(
                UnitTypeKind::Nullable(inner)
                | UnitTypeKind::EnumCase { root: inner, .. }
                | UnitTypeKind::StaticSelf(inner),
            ) => self.map_value_is_storable(*inner),
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) => {
                self.nominals
                    .get(declaration)
                    .is_some_and(|nominal| nominal.kind() != NominalKind::Interface)
                    && !self.invalid_inline_nominals.contains(declaration)
                    && self
                        .storage_requirements
                        .representation_arguments(*declaration, arguments)
                        .all(|argument| self.map_value_is_storable(argument))
            }
            _ => false,
        }
    }

    fn direct_interface_targets(&self, owner: DeclarationId) -> Vec<DeclarationId> {
        self.nominals
            .get(&owner)
            .into_iter()
            .flat_map(|nominal| nominal.direct_interfaces())
            .filter_map(|ty| self.nominal_declaration(*ty))
            .collect()
    }

    fn substitute_type(
        &mut self,
        ty: UnitTypeId,
        substitutions: &BTreeMap<UnitSymbolId, UnitTypeId>,
    ) -> Result<UnitTypeId, CompilationUnitTypeError> {
        let kind = self.types.get(ty).cloned().unwrap_or(UnitTypeKind::Error);
        let substituted = match kind {
            UnitTypeKind::TypeParameter(symbol) => {
                return Ok(substitutions.get(&symbol).copied().unwrap_or(ty));
            }
            UnitTypeKind::Nullable(inner) => {
                UnitTypeKind::Nullable(self.substitute_type(inner, substitutions)?)
            }
            UnitTypeKind::Function {
                move_only,
                parameters,
                return_type,
            } => UnitTypeKind::Function {
                move_only,
                parameters: parameters
                    .into_iter()
                    .map(|parameter| {
                        Ok(UnitFunctionParameterType::new(
                            parameter.mode(),
                            self.substitute_type(parameter.ty(), substitutions)?,
                        ))
                    })
                    .collect::<Result<Vec<_>, CompilationUnitTypeError>>()?,
                return_type: self.substitute_type(return_type, substitutions)?,
            },
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } => UnitTypeKind::Nominal {
                declaration,
                arguments: arguments
                    .into_iter()
                    .map(|argument| self.substitute_type(argument, substitutions))
                    .collect::<Result<Vec<_>, _>>()?,
            },
            UnitTypeKind::Intrinsic {
                constructor,
                arguments,
            } => UnitTypeKind::Intrinsic {
                constructor,
                arguments: arguments
                    .into_iter()
                    .map(|argument| self.substitute_type(argument, substitutions))
                    .collect::<Result<Vec<_>, _>>()?,
            },
            UnitTypeKind::StaticSelf(interface) => {
                UnitTypeKind::StaticSelf(self.substitute_type(interface, substitutions)?)
            }
            other => return Ok(self.types.intern(other)),
        };
        Ok(self.types.intern(substituted))
    }

    fn satisfies_interface(
        &mut self,
        actual: UnitTypeId,
        expected: UnitTypeId,
    ) -> Result<bool, CompilationUnitTypeError> {
        if actual == expected {
            return Ok(true);
        }
        let display = crate::type_checking::display::is_interface(
            &self.types,
            expected,
            self.names.builtin_display_declaration(),
        );
        match self.types.get(actual).cloned() {
            Some(UnitTypeKind::Builtin(ty)) if display => {
                Ok(crate::type_checking::display::builtin_witness(ty))
            }
            Some(UnitTypeKind::EnumCase { root, .. }) if display => {
                self.satisfies_interface(root, expected)
            }
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) => {
                let nominal = self.nominals[&declaration].clone();
                let substitutions = nominal
                    .type_parameters()
                    .iter()
                    .copied()
                    .zip(arguments)
                    .collect::<BTreeMap<_, _>>();
                for interface in nominal.interfaces() {
                    if self.substitute_type(*interface, &substitutions)? == expected {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Some(UnitTypeKind::TypeParameter(symbol)) => {
                let Some(UnitTypeParameterBound::Interface(bound)) = self
                    .type_parameters
                    .get(&symbol)
                    .map(|descriptor| descriptor.bound())
                else {
                    return Ok(false);
                };
                self.satisfies_interface(bound, expected)
            }
            _ => Ok(false),
        }
    }

    fn direct_interface_context(&self, mut ty: UnitTypeId) -> Vec<UnitTypeId> {
        for _ in 0..8 {
            match self.types.get(ty) {
                Some(
                    UnitTypeKind::EnumCase { root: inner, .. } | UnitTypeKind::StaticSelf(inner),
                ) => {
                    ty = *inner;
                }
                Some(UnitTypeKind::Nominal { declaration, .. }) => {
                    return self
                        .nominals
                        .get(declaration)
                        .map(|nom| nom.interfaces().to_vec())
                        .unwrap_or_default();
                }
                Some(UnitTypeKind::TypeParameter(symbol)) => {
                    return match self.type_parameters.get(symbol).map(|d| d.bound()) {
                        Some(UnitTypeParameterBound::Interface(bound)) => vec![bound],
                        _ => Vec::new(),
                    };
                }
                _ => return Vec::new(),
            }
        }
        Vec::new()
    }

    fn unit_symbol_span(
        &self,
        symbol: UnitSymbolId,
    ) -> Result<crate::source::Span, CompilationUnitTypeError> {
        self.names.source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols()
            .get(symbol.symbol().index())
            .map(|symbol| symbol.span())
            .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)
    }
}

const fn marker_span(marker: NameMarker) -> crate::source::Span {
    match marker {
        NameMarker::Present(span) | NameMarker::Missing(span) | NameMarker::Error(span) => span,
    }
}
