mod box_arguments;
mod callable;
mod type_resolution;
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ast::{ItemId, TypeRefId},
    diagnostic::{Diagnostic, Severity, codes},
    name_resolution::{
        DeclarationId, DeclarationVisibility, Namespace, SourceUnitId, SourceUnitInput, SymbolId,
        SymbolKind, UnitReferenceTarget, UnitSymbolId, ValidatedCompilationUnitNames,
        ordered_unit_diagnostics,
    },
    parser::{
        ClassifierBody, ClassifierDeclaration, ClassifierKind, DeclarationModifiers, FunctionForm,
        Item, NameMarker, ParameterModeMarker, ParsedFile, SyntaxAst, TypePathSegment, TypeRef,
        ValueParameter, VisibilityModifier,
    },
    source::{SourceMap, Span},
    type_checking::{
        BuiltinType, DeferredReason, EnvironmentType, ExternalTypeBinding,
        IntrinsicTypeConstructor, NominalKind, ParameterMode, TypeCheckingError, TypeEnvironment,
    },
};

use super::{
    CompilationUnitSignatureFacts, CompilationUnitSignatures, CompilationUnitTypeError,
    SignatureProvenance, UnitCallableParameter, UnitCallableReceiver, UnitCallableSignature,
    UnitCallableTarget, UnitDeclarationSignature, UnitDelegationPlan, UnitEnumCaseSignature,
    UnitFieldSignature, UnitFunctionParameterType, UnitNominalSignature,
    UnitStaticDispatchOverride, UnitTypeId, UnitTypeKind, UnitTypeParameterBound,
    UnitTypeParameterDescriptor, UnitTypeRefId, UnitTypeTable,
    shapes::{duplicate_member_shapes, duplicate_top_level_shapes},
};

mod constants;
mod enum_case;
mod graph;
mod range_carrier;
mod recovery;
mod trusted_extension;

pub(crate) use recovery::collect_compilation_unit_signatures_recovering;
pub(super) use recovery::{collect_signatures_with_files, diagnosed_missing_name};

/// 收集 canonical compilation unit 的全部顶层、nominal 与 callable signatures。
///
/// 本入口只消费无名称错误的 validated product。它不会逐文件构造互不兼容的 `TypeTable`，
/// 也不会把已知 source declaration 伪装成 compiler external symbol。
pub fn collect_compilation_unit_signatures(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
) -> Result<CompilationUnitSignatures, CompilationUnitTypeError> {
    collect_compilation_unit_signatures_recovering(sources, inputs, names.names(), environment)
}

struct SignatureCollector<'a> {
    sources: &'a SourceMap,
    inputs: Vec<&'a ParsedFile>,
    names: &'a crate::name_resolution::CompilationUnitNames,
    environment: &'a TypeEnvironment,
    types: UnitTypeTable,
    references: BTreeMap<(SourceUnitId, usize, usize, u8), UnitReferenceTarget>,
    symbols_by_span: Vec<BTreeMap<(usize, usize), SymbolId>>,
    symbol_types: BTreeMap<UnitSymbolId, UnitTypeId>,
    constant_declarations: BTreeMap<UnitSymbolId, (DeclarationId, DeclarationVisibility)>,
    nominal_types: BTreeMap<DeclarationId, UnitTypeId>,
    nominal_by_root: BTreeMap<(SourceUnitId, usize), DeclarationId>,
    nominals: BTreeMap<DeclarationId, UnitNominalSignature>,
    type_parameters: BTreeMap<UnitSymbolId, UnitTypeParameterDescriptor>,
    interface_edge_spans: BTreeMap<(DeclarationId, DeclarationId), Span>,
    type_ref_types: BTreeMap<UnitTypeRefId, UnitTypeId>,
    invalid_inline_nominals: BTreeSet<DeclarationId>,
    storage_requirements: super::storage_requirements::StorageRequirements,
    delegations: Vec<UnitDelegationPlan>,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> SignatureCollector<'a> {
    fn new(
        sources: &'a SourceMap,
        inputs: Vec<&'a ParsedFile>,
        names: &'a crate::name_resolution::CompilationUnitNames,
        environment: &'a TypeEnvironment,
    ) -> Result<Self, CompilationUnitTypeError> {
        let mut references = BTreeMap::new();
        for reference in names.references() {
            let Some(namespace) = reference.namespace() else {
                continue;
            };
            let key = (
                reference.source_unit(),
                reference.span().start(),
                reference.span().end(),
                namespace_rank(namespace),
            );
            if let Some(previous) = references.insert(key, reference.target().clone())
                && previous != *reference.target()
            {
                return Err(CompilationUnitTypeError::MismatchedInputs);
            }
        }
        let symbols_by_span = names
            .source_units()
            .iter()
            .map(|source| {
                source
                    .resolution()
                    .symbols()
                    .iter()
                    .map(|symbol| ((symbol.span().start(), symbol.span().end()), symbol.id()))
                    .collect()
            })
            .collect();
        Ok(Self {
            sources,
            inputs,
            names,
            environment,
            types: UnitTypeTable::new(),
            references,
            symbols_by_span,
            symbol_types: BTreeMap::new(),
            constant_declarations: BTreeMap::new(),
            nominal_types: BTreeMap::new(),
            nominal_by_root: BTreeMap::new(),
            nominals: BTreeMap::new(),
            type_parameters: BTreeMap::new(),
            interface_edge_spans: BTreeMap::new(),
            type_ref_types: BTreeMap::new(),
            invalid_inline_nominals: BTreeSet::new(),
            storage_requirements: Default::default(),
            delegations: Vec::new(),
            diagnostics: Vec::new(),
        })
    }

    fn run(mut self) -> Result<CompilationUnitSignatures, CompilationUnitTypeError> {
        self.predeclare_type_parameters();
        self.predeclare_nominals()?;
        self.collect_nominal_signatures()?;
        self.collect_type_parameter_bounds()?;
        self.check_interface_cycles()?;
        self.compute_interface_closures()?;
        let declarations = self.collect_declarations()?;
        self.storage_requirements = super::storage_requirements::collect(
            &self.types,
            &self.nominals.values().collect::<Vec<_>>(),
            &self.type_parameters,
        );
        self.validate_type_argument_bounds()?;
        self.check_range_types()?;
        self.check_duplicate_top_level_shapes(&declarations)?;
        let diagnostics = ordered_unit_diagnostics(
            self.sources,
            self.names.index().source_units(),
            &self.diagnostics,
        )?
        .into_iter()
        .cloned()
        .collect();
        let input_index = self.names.index().clone();
        let environment_snapshot_owner = self.environment.snapshot_owner().clone();
        let name_analysis_owners = self
            .names
            .source_units()
            .iter()
            .map(|source| source.resolution().analysis_owner().clone())
            .collect();
        let provenance = SignatureProvenance::new(
            input_index,
            environment_snapshot_owner,
            name_analysis_owners,
            self.names.is_valid(),
        );
        Ok(CompilationUnitSignatures::new(
            provenance,
            self.types,
            CompilationUnitSignatureFacts {
                declarations,
                symbol_types: self.symbol_types,
                constant_declarations: self.constant_declarations,
                type_ref_types: self.type_ref_types,
                type_parameters: self.type_parameters,
                invalid_inline_nominals: self.invalid_inline_nominals,
                storage_requirements: self.storage_requirements,
                delegations: self.delegations,
            },
            diagnostics,
        ))
    }

    fn predeclare_type_parameters(&mut self) {
        for source in self.names.source_units() {
            for symbol in source.resolution().symbols() {
                if symbol.kind() != SymbolKind::TypeParameter {
                    continue;
                }
                let unit_symbol = UnitSymbolId::new(source.source_unit(), symbol.id());
                let ty = self.types.intern(UnitTypeKind::TypeParameter(unit_symbol));
                self.symbol_types.insert(unit_symbol, ty);
                self.type_parameters
                    .insert(unit_symbol, UnitTypeParameterDescriptor::new(unit_symbol));
            }
        }
    }

    fn predeclare_nominals(&mut self) -> Result<(), CompilationUnitTypeError> {
        for declaration in self.names.index().declarations() {
            if declaration.namespace() != Namespace::Type
                || declaration.kind() != SymbolKind::Classifier
            {
                continue;
            }
            let source = declaration.source_unit();
            let item = unwrapped_item(self.inputs[source.index()].ast(), declaration.root())?;
            let Item::Classifier(classifier) = item else {
                return Err(CompilationUnitTypeError::MissingDeclarationSymbol);
            };
            let symbol = self
                .names
                .declaration_symbol(declaration.id())
                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
            let type_parameters = classifier
                .type_parameters
                .iter()
                .filter_map(|parameter| self.marker_symbol(source, parameter.name))
                .collect::<Vec<_>>();
            let arguments = type_parameters
                .iter()
                .map(|symbol| {
                    self.symbol_types
                        .get(symbol)
                        .copied()
                        .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let ty = self.types.intern(UnitTypeKind::Nominal {
                declaration: declaration.id(),
                arguments,
            });
            self.symbol_types.insert(symbol, ty);
            self.nominal_types.insert(declaration.id(), ty);
            self.nominal_by_root
                .insert((source, declaration.root().index()), declaration.id());
            self.nominals.insert(
                declaration.id(),
                UnitNominalSignature::new(
                    declaration.id(),
                    symbol,
                    nominal_kind(&classifier.kind),
                    ty,
                    type_parameters,
                ),
            );
        }
        Ok(())
    }

    fn collect_nominal_signatures(&mut self) -> Result<(), CompilationUnitTypeError> {
        let ids = self.nominals.keys().copied().collect::<Vec<_>>();
        for id in ids {
            let declaration = &self.names.index().declarations()[id.index()];
            let source = declaration.source_unit();
            let item = unwrapped_item(self.inputs[source.index()].ast(), declaration.root())?;
            let Item::Classifier(classifier) = item else {
                return Err(CompilationUnitTypeError::MissingDeclarationSymbol);
            };
            let interfaces = self.collect_direct_interfaces(source, classifier, id)?;
            let mut fields = Vec::new();
            if let Some(constructor) = &classifier.primary_constructor {
                for field in &constructor.fields {
                    // 缺名字段没有 symbol，但其类型引用仍属于布局检查的真实输入。
                    let ty = self.resolve_type_ref(source, field.type_ref)?;
                    let Some(symbol) = self.marker_symbol(source, field.name) else {
                        continue;
                    };
                    self.symbol_types.insert(symbol, ty);
                    fields.push(UnitFieldSignature::new(
                        symbol,
                        self.marker_text(field.name)?.unwrap_or_default(),
                        ty,
                        marker_span(field.name),
                        normalized_visibility(field.visibility),
                    ));
                }
            }
            let enum_cases = self.collect_enum_cases(source, classifier, id)?;
            let mut members = Vec::new();
            let mut companion_members = Vec::new();
            let mut deinit = None;
            let mut deinit_count = 0;
            if let Some(body) = &classifier.body {
                for &member in &body.members {
                    if let Item::Deinit { body, .. } =
                        unwrapped_item(self.inputs[source.index()].ast(), member)?
                    {
                        deinit_count += 1;
                        if deinit_count > 1 {
                            let span = self.inputs[source.index()]
                                .ast()
                                .items()
                                .get(member)
                                .map_err(TypeCheckingError::from)?
                                .span();
                            self.emit(
                                codes::DUPLICATE_CALLABLE_SHAPE,
                                "class can declare at most one 'deinit' member",
                                span,
                            )?;
                        } else {
                            deinit = Some((member, *body));
                        }
                    }
                }
                self.collect_member_constant_types(source, id, body)?;
                let owner = self
                    .nominals
                    .get(&id)
                    .map(|nominal| (nominal.ty(), nominal.kind()))
                    .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
                self.collect_member_callables(
                    source,
                    body,
                    owner,
                    &mut members,
                    &mut companion_members,
                )?;
            }
            self.check_duplicate_member_shapes(&members)?;
            self.check_duplicate_member_shapes(&companion_members)?;
            let nominal = self
                .nominals
                .get_mut(&id)
                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
            nominal.set_direct_interfaces(interfaces);
            nominal.set_fields(fields);
            nominal.set_enum_cases(enum_cases);
            nominal.set_members(members);
            nominal.set_companion_members(companion_members);
            nominal.set_deinit(deinit.map(|(item, body)| {
                crate::type_checking::UnitDeinitDescriptor::new(
                    id,
                    super::UnitItemId::new(source, item),
                    super::UnitStatementId::new(source, body),
                    nominal.ty(),
                )
            }));
        }
        Ok(())
    }

    fn collect_enum_cases(
        &mut self,
        source: SourceUnitId,
        classifier: &ClassifierDeclaration,
        nominal: DeclarationId,
    ) -> Result<Vec<UnitEnumCaseSignature>, CompilationUnitTypeError> {
        let Some(body) = &classifier.body else {
            return Ok(Vec::new());
        };
        let root = self
            .names
            .declaration_symbol(nominal)
            .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
        let root_type = self.nominal_types[&nominal];
        let cases = self.names.source_units()[source.index()]
            .resolution()
            .enum_cases()
            .iter()
            .filter(|case| case.root() == root.symbol())
            .cloned()
            .collect::<Vec<_>>();
        let mut result = Vec::new();
        for case in cases {
            let variant = body
                .variants
                .iter()
                .find(|variant| variant.span == case.span())
                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
            let mut payloads = Vec::new();
            let mut symbols = case.payloads().iter();
            for parameter in &variant.parameters {
                let ty = self.resolve_type_ref(source, parameter.type_ref)?;
                // 名称阶段只为有名 payload 建立 symbol；按位置配对会让其后的类型错位。
                if !matches!(parameter.name, NameMarker::Present(_)) {
                    continue;
                }
                let symbol = symbols
                    .next()
                    .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
                let unit_symbol = UnitSymbolId::new(source, *symbol);
                self.symbol_types.insert(unit_symbol, ty);
                payloads.push(UnitFieldSignature::new(
                    unit_symbol,
                    self.marker_text(parameter.name)?.unwrap_or_default(),
                    ty,
                    marker_span(parameter.name),
                    DeclarationVisibility::Public,
                ));
            }
            let value_symbol = UnitSymbolId::new(source, case.value_symbol());
            let type_symbol = UnitSymbolId::new(source, case.type_symbol());
            let case_type = self.types.intern(UnitTypeKind::EnumCase {
                case: type_symbol,
                root: root_type,
            });
            let value_type = if payloads.is_empty() {
                root_type
            } else {
                self.types.intern(UnitTypeKind::Function {
                    move_only: false,
                    parameters: payloads
                        .iter()
                        .map(|payload| {
                            UnitFunctionParameterType::new(ParameterMode::Value, payload.ty())
                        })
                        .collect(),
                    return_type: root_type,
                })
            };
            self.symbol_types.insert(type_symbol, case_type);
            self.symbol_types.insert(value_symbol, value_type);
            result.push(UnitEnumCaseSignature::new(
                value_symbol,
                type_symbol,
                self.marker_text(variant.name)?.unwrap_or_default(),
                marker_span(variant.name),
                case_type,
                value_type,
                payloads,
            ));
        }
        Ok(result)
    }

    fn collect_member_callables(
        &mut self,
        source: SourceUnitId,
        body: &ClassifierBody,
        owner: (UnitTypeId, NominalKind),
        members: &mut Vec<UnitCallableSignature>,
        companion_members: &mut Vec<UnitCallableSignature>,
    ) -> Result<(), CompilationUnitTypeError> {
        for item in &body.members {
            match unwrapped_item(self.inputs[source.index()].ast(), *item)? {
                Item::Function { name, .. }
                    if diagnosed_missing_name(self.inputs[source.index()], *name) => {}
                Item::Function { .. } => members.push(
                    self.callable_signature(
                        source,
                        *item,
                        UnitCallableTarget::Symbol(
                            self.item_symbol(source, *item)?
                                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?,
                        ),
                        Some(owner),
                    )?,
                ),
                Item::Companion(companion) => {
                    for companion_item in &companion.body.members {
                        let Item::Function { name, .. } =
                            unwrapped_item(self.inputs[source.index()].ast(), *companion_item)?
                        else {
                            continue;
                        };
                        if diagnosed_missing_name(self.inputs[source.index()], *name) {
                            continue;
                        }
                        companion_members.push(
                            self.callable_signature(
                                source,
                                *companion_item,
                                UnitCallableTarget::Symbol(
                                    self.item_symbol(source, *companion_item)?.ok_or(
                                        CompilationUnitTypeError::MissingDeclarationSymbol,
                                    )?,
                                ),
                                None,
                            )?,
                        );
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn collect_declarations(
        &mut self,
    ) -> Result<Vec<UnitDeclarationSignature>, CompilationUnitTypeError> {
        let mut signatures = Vec::with_capacity(self.names.index().declarations().len());
        for declaration in self.names.index().declarations() {
            let source = declaration.source_unit();
            let symbol = self
                .names
                .declaration_symbol(declaration.id())
                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
            let item = unwrapped_item(self.inputs[source.index()].ast(), declaration.root())?;
            let (ty, callable, nominal) = match item {
                Item::Function { .. } => {
                    let callable = self.callable_signature(
                        source,
                        declaration.root(),
                        UnitCallableTarget::Declaration(declaration.id()),
                        None,
                    )?;
                    (callable.callable_type(), Some(callable), None)
                }
                Item::Variable { type_ref, .. } | Item::Constant { type_ref, .. } => {
                    let ty = match type_ref {
                        Some(type_ref) => self.resolve_type_ref(source, *type_ref)?,
                        None => self
                            .types
                            .intern(UnitTypeKind::Deferred(DeferredReason::ForwardValueType)),
                    };
                    (ty, None, None)
                }
                Item::Classifier(_) if declaration.namespace() == Namespace::Type => {
                    let nominal = self
                        .nominals
                        .get(&declaration.id())
                        .cloned()
                        .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
                    (nominal.ty(), None, Some(nominal))
                }
                Item::Classifier(_) => {
                    let nominal = self
                        .nominal_by_root
                        .get(&(source, declaration.root().index()))
                        .and_then(|id| self.nominal_types.get(id))
                        .copied()
                        .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
                    (nominal, None, None)
                }
                _ => return Err(CompilationUnitTypeError::MissingDeclarationSymbol),
            };
            self.symbol_types.insert(symbol, ty);
            signatures.push(UnitDeclarationSignature::new(
                declaration.id(),
                symbol,
                declaration.package(),
                ty,
                callable,
                nominal,
            ));
        }
        Ok(signatures)
    }

    fn check_duplicate_top_level_shapes(
        &mut self,
        declarations: &[UnitDeclarationSignature],
    ) -> Result<(), CompilationUnitTypeError> {
        for (primary, first) in
            duplicate_top_level_shapes(self.names.index(), declarations, &self.types)
        {
            self.emit_with_label(
                codes::DUPLICATE_CALLABLE_SHAPE,
                "duplicate callable signature",
                primary,
                first,
                "first declaration with this shape is here",
            )?;
        }
        Ok(())
    }

    fn check_duplicate_member_shapes(
        &mut self,
        members: &[UnitCallableSignature],
    ) -> Result<(), CompilationUnitTypeError> {
        for (primary, first) in duplicate_member_shapes(members, &self.types) {
            self.emit_with_label(
                codes::DUPLICATE_CALLABLE_SHAPE,
                "duplicate callable signature",
                primary,
                first,
                "first declaration with this shape is here",
            )?;
        }
        Ok(())
    }

    fn item_symbol(
        &self,
        source: SourceUnitId,
        item: ItemId,
    ) -> Result<Option<UnitSymbolId>, CompilationUnitTypeError> {
        let item = unwrapped_item(self.inputs[source.index()].ast(), item)?;
        let marker = match item {
            Item::Function { name, .. }
            | Item::Variable { name, .. }
            | Item::Constant { name, .. } => Some(*name),
            Item::Classifier(classifier) => Some(classifier.name),
            _ => None,
        };
        Ok(marker.and_then(|marker| self.marker_symbol(source, marker)))
    }

    fn marker_symbol(&self, source: SourceUnitId, marker: NameMarker) -> Option<UnitSymbolId> {
        let NameMarker::Present(span) = marker else {
            return None;
        };
        self.symbols_by_span[source.index()]
            .get(&(span.start(), span.end()))
            .copied()
            .map(|symbol| UnitSymbolId::new(source, symbol))
    }

    fn marker_text(&self, marker: NameMarker) -> Result<Option<String>, CompilationUnitTypeError> {
        let NameMarker::Present(span) = marker else {
            return Ok(None);
        };
        self.sources
            .slice(span)
            .map(str::to_owned)
            .map(Some)
            .map_err(TypeCheckingError::from)
            .map_err(CompilationUnitTypeError::from)
    }

    fn reference(
        &self,
        source: SourceUnitId,
        span: Span,
        namespace: Namespace,
    ) -> Option<&UnitReferenceTarget> {
        self.references
            .get(&(source, span.start(), span.end(), namespace_rank(namespace)))
    }

    fn builtin(&mut self, builtin: BuiltinType) -> UnitTypeId {
        self.types.intern(UnitTypeKind::Builtin(builtin))
    }

    fn error_type(&mut self) -> UnitTypeId {
        self.types.intern(UnitTypeKind::Error)
    }

    fn is_error(&self, ty: UnitTypeId) -> bool {
        matches!(self.types.get(ty), Some(UnitTypeKind::Error))
    }

    fn nominal_declaration(&self, ty: UnitTypeId) -> Option<DeclarationId> {
        match self.types.get(ty) {
            Some(UnitTypeKind::Nominal { declaration, .. }) => Some(*declaration),
            _ => None,
        }
    }

    fn argument_primary(&self, source: SourceUnitId, segment: &TypePathSegment) -> Span {
        segment
            .arguments
            .first()
            .and_then(|argument| {
                self.inputs[source.index()]
                    .ast()
                    .type_refs()
                    .get(*argument)
                    .ok()
            })
            .map_or(segment.name_span, |node| node.span())
    }

    fn emit_arity(
        &mut self,
        primary: Span,
        label: Span,
        message: &str,
    ) -> Result<(), CompilationUnitTypeError> {
        self.emit_with_label(
            codes::TYPE_ARGUMENT_ARITY,
            message,
            primary,
            label,
            "type is declared here",
        )
    }

    fn emit(
        &mut self,
        code: &str,
        message: &str,
        primary: Span,
    ) -> Result<(), CompilationUnitTypeError> {
        let code = codes::catalog()?.resolve(code)?;
        self.diagnostics.push(Diagnostic::new(
            self.sources,
            Severity::Error,
            code,
            message,
            primary,
        )?);
        Ok(())
    }

    fn emit_with_label(
        &mut self,
        code: &str,
        message: &str,
        primary: Span,
        label: Span,
        label_message: &str,
    ) -> Result<(), CompilationUnitTypeError> {
        let code = codes::catalog()?.resolve(code)?;
        let mut diagnostic =
            Diagnostic::new(self.sources, Severity::Error, code, message, primary)?;
        diagnostic.add_label(self.sources, label, label_message)?;
        self.diagnostics.push(diagnostic);
        Ok(())
    }
}

fn unwrapped_item(ast: &SyntaxAst, id: ItemId) -> Result<&Item, CompilationUnitTypeError> {
    let mut item = ast
        .items()
        .get(id)
        .map_err(TypeCheckingError::from)?
        .payload();
    while let Item::Modified { declaration, .. } = item {
        item = ast
            .items()
            .get(*declaration)
            .map_err(TypeCheckingError::from)?
            .payload();
    }
    Ok(item)
}

fn item_visibility(
    ast: &SyntaxAst,
    id: ItemId,
) -> Result<DeclarationVisibility, CompilationUnitTypeError> {
    let item = ast
        .items()
        .get(id)
        .map_err(TypeCheckingError::from)?
        .payload();
    Ok(match item {
        Item::Modified { modifiers, .. } => normalized_visibility(modifiers.visibility),
        _ => DeclarationVisibility::Public,
    })
}

fn item_modifiers(
    ast: &SyntaxAst,
    id: ItemId,
) -> Result<DeclarationModifiers, CompilationUnitTypeError> {
    let item = ast
        .items()
        .get(id)
        .map_err(TypeCheckingError::from)?
        .payload();
    Ok(match item {
        Item::Modified { modifiers, .. } => *modifiers,
        _ => DeclarationModifiers::default(),
    })
}

const fn normalized_visibility(visibility: Option<VisibilityModifier>) -> DeclarationVisibility {
    match visibility {
        Some(VisibilityModifier::Internal(_)) => DeclarationVisibility::Internal,
        Some(VisibilityModifier::Private(_)) => DeclarationVisibility::Private,
        Some(VisibilityModifier::Public(_)) | None => DeclarationVisibility::Public,
    }
}

const fn namespace_rank(namespace: Namespace) -> u8 {
    match namespace {
        Namespace::Type => 0,
        Namespace::Value => 1,
    }
}

const fn parameter_mode(marker: Option<ParameterModeMarker>) -> ParameterMode {
    match marker {
        None | Some(ParameterModeMarker::Borrow(_)) => ParameterMode::Borrow,
        Some(ParameterModeMarker::Own(_)) => ParameterMode::Value,
        Some(ParameterModeMarker::Inout(_)) => ParameterMode::Inout,
    }
}

const fn parameter_mode_marker_span(marker: ParameterModeMarker) -> Span {
    match marker {
        ParameterModeMarker::Own(span)
        | ParameterModeMarker::Borrow(span)
        | ParameterModeMarker::Inout(span) => span,
    }
}

const fn marker_span(marker: NameMarker) -> Span {
    match marker {
        NameMarker::Present(span) | NameMarker::Missing(span) | NameMarker::Error(span) => span,
    }
}

const fn nominal_kind(kind: &ClassifierKind) -> NominalKind {
    match kind {
        ClassifierKind::ValueClass { .. } => NominalKind::ValueClass,
        ClassifierKind::Class { .. } => NominalKind::Class,
        ClassifierKind::Interface { .. } => NominalKind::Interface,
        ClassifierKind::EnumClass { .. } => NominalKind::EnumClass,
        ClassifierKind::Object { .. } => NominalKind::Object,
    }
}
