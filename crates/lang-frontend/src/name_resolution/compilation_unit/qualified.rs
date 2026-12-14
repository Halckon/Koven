use std::collections::BTreeSet;

use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::{NameResolutionError, Namespace, ReferenceTarget, ScopeKind},
    parser::{
        ClassifierKind, Expression, Item, NameMarker, SyntaxAst, TypeRef, VisibilityModifier,
    },
    source::Span,
};

use super::{DeclarationBinding, UnitResolver, namespace_rank, source_unit_id, span_key};
use crate::name_resolution::{
    CompilationUnitNameError, DeclarationId, SourceUnitId, UnitNameReference, UnitReferenceTarget,
    UnitSymbolId,
};

impl UnitResolver<'_> {
    pub(super) fn resolve_qualified_paths(&mut self) -> Result<(), CompilationUnitNameError> {
        for source_index in 0..self.inputs.len() {
            self.resolve_qualified_type_paths(source_index)?;
            self.resolve_qualified_expression_paths(source_index)?;
        }
        Ok(())
    }

    fn resolve_qualified_type_paths(
        &mut self,
        source_index: usize,
    ) -> Result<(), CompilationUnitNameError> {
        let paths = self.inputs[source_index]
            .ast()
            .type_refs()
            .iter()
            .filter_map(|(_, node)| {
                let TypeRef::Qualified { segments, .. } = node.payload() else {
                    return None;
                };
                (segments.len() > 1).then(|| {
                    segments
                        .iter()
                        .map(|segment| segment.name_span)
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        let source = source_unit_id(source_index);
        for spans in paths {
            if self.has_lexical_root(source, spans[0]) {
                self.resolve_local_enum_type_path(source, &spans)?;
                continue;
            }
            if !self.try_relative_static_path(source, &spans, Namespace::Type)?
                && !self.has_external_root(source, spans[0])
            {
                self.try_absolute_qualified_path(source, &spans, Namespace::Type, false)?;
            }
        }
        Ok(())
    }

    /// Complete the case identity after every local classifier has been resolved.
    fn resolve_local_enum_type_path(
        &mut self,
        source: SourceUnitId,
        spans: &[Span],
    ) -> Result<(), CompilationUnitNameError> {
        let [head, tail] = spans else {
            return Ok(());
        };
        let resolution = &self.local[source.index()];
        let Some(root) = resolution.references().iter().find_map(|reference| {
            if reference.span() != *head || reference.namespace() != Namespace::Type {
                return None;
            }
            match reference.target() {
                ReferenceTarget::Symbol(symbol) => Some(*symbol),
                _ => None,
            }
        }) else {
            return Ok(());
        };
        if !resolution
            .enum_cases()
            .iter()
            .any(|case| case.root() == root)
        {
            return Ok(());
        }
        let name = self
            .sources
            .slice(*tail)
            .map_err(NameResolutionError::from)?;
        let case = resolution.enum_cases().iter().find(|case| {
            case.root() == root && resolution.symbols()[case.type_symbol().index()].name() == name
        });
        let target = case.map_or(UnitReferenceTarget::Unresolved, |case| {
            UnitReferenceTarget::Symbol(UnitSymbolId::new(source, case.type_symbol()))
        });
        // Never let a missing case fall back to an unrelated file-level type.
        // The already-bound root and all other local references remain unchanged.
        self.suppressed_unresolved[source.index()].insert(span_key(*tail));
        if matches!(target, UnitReferenceTarget::Unresolved) {
            self.push_diagnostic(codes::UNRESOLVED_NAME, "unresolved enum case type", *tail)?;
        }
        self.references.push(UnitNameReference::new(
            source,
            *tail,
            Some(Namespace::Type),
            target,
        ));
        Ok(())
    }

    fn resolve_qualified_expression_paths(
        &mut self,
        source_index: usize,
    ) -> Result<(), CompilationUnitNameError> {
        let ast = self.inputs[source_index].ast();
        let member_receivers = ast
            .expressions()
            .iter()
            .filter_map(|(_, node)| match node.payload() {
                Expression::Member {
                    receiver,
                    safe: false,
                    ..
                } => Some(receiver.index()),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let call_callees = ast
            .expressions()
            .iter()
            .filter_map(|(_, node)| match node.payload() {
                Expression::Call { callee, .. } => Some(callee.index()),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let roots = ast
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                if member_receivers.contains(&id.index())
                    || !matches!(node.payload(), Expression::Member { safe: false, .. })
                {
                    return None;
                }
                flatten_member_path(ast, id)
                    .map(|spans| (call_callees.contains(&id.index()), spans))
            })
            .collect::<Vec<_>>();
        let source = source_unit_id(source_index);
        for (allow_type_fallback, spans) in roots {
            if self.has_lexical_root(source, spans[0]) {
                self.resolve_local_constant_path(source, &spans)?;
                continue;
            }
            if !self.try_relative_static_path(source, &spans, Namespace::Value)?
                && !self.has_external_root(source, spans[0])
            {
                self.try_absolute_qualified_path(
                    source,
                    &spans,
                    Namespace::Value,
                    allow_type_fallback,
                )?;
            }
        }
        Ok(())
    }

    /// Complete local constant paths with their proven declaration qualifier and constant tail.
    fn resolve_local_constant_path(
        &mut self,
        source: SourceUnitId,
        spans: &[Span],
    ) -> Result<(), CompilationUnitNameError> {
        if spans.len() < 2 {
            return Ok(());
        }
        let resolution = &self.local[source.index()];
        let Some(symbol) = resolution.references().iter().find_map(|reference| {
            if reference.span() != spans[0] {
                return None;
            }
            let ReferenceTarget::Symbol(symbol) = reference.target() else {
                return None;
            };
            resolution.symbols().get(symbol.index()).filter(|symbol| {
                matches!(
                    symbol.kind(),
                    crate::name_resolution::SymbolKind::Classifier
                        | crate::name_resolution::SymbolKind::ObjectValue
                )
            })
        }) else {
            return Ok(());
        };
        let Some(declaration) = self.index.declarations().iter().find(|declaration| {
            declaration.source_unit() == source
                && declaration.name_span() == symbol.span()
                && declaration.namespace() == Namespace::Type
        }) else {
            return Ok(());
        };
        let Some(&root) = self.declaration_symbols.get(&declaration.id()) else {
            return Ok(());
        };
        let member = self
            .sources
            .slice(spans[1])
            .map_err(NameResolutionError::from)?;
        let targets = self.static_members(
            source,
            root,
            member,
            Namespace::Value,
            self.is_object(declaration.id()),
            true,
        );
        // Local owner visibility belongs to the type checker; private functions are not missing.
        if targets.is_empty() {
            let already_unresolved = resolution.references().iter().any(|reference| {
                reference.span() == spans[1]
                    && reference.namespace() == Namespace::Value
                    && matches!(reference.target(), ReferenceTarget::Unresolved)
            });
            if spans.len() == 2
                && !already_unresolved
                && !self.object_has_supertypes(declaration.id())
            {
                self.replace_qualified_root_with_error(source, spans, 1)?;
            }
            return Ok(());
        }
        if let [target] = targets.as_slice()
            && self.local[target.source_unit().index()].symbols()[target.symbol().index()].kind()
                == crate::name_resolution::SymbolKind::Constant
        {
            // A selected object constant uses its declaration namespace, not a runtime receiver.
            // Keep the lexical value role; publish the already-proven type identity only here.
            if symbol.kind() == crate::name_resolution::SymbolKind::ObjectValue {
                self.references.push(UnitNameReference::new(
                    source,
                    spans[0],
                    Some(Namespace::Type),
                    UnitReferenceTarget::Declaration(declaration.id()),
                ));
            }
            self.references.push(UnitNameReference::new(
                source,
                spans[1],
                Some(Namespace::Value),
                UnitReferenceTarget::Symbol(*target),
            ));
            self.suppressed_unresolved[source.index()].insert(span_key(spans[1]));
        }
        Ok(())
    }

    fn has_lexical_root(&self, source: SourceUnitId, span: Span) -> bool {
        self.local[source.index()]
            .references()
            .iter()
            .any(|reference| {
                reference.span() == span
                    && matches!(
                        reference.target(),
                        ReferenceTarget::Symbol(_)
                            | ReferenceTarget::OverloadSet(_)
                            | ReferenceTarget::EnumCasePayloadCandidates(_)
                            | ReferenceTarget::LaterLocal(_)
                    )
            })
    }

    fn has_external_root(&self, source: SourceUnitId, span: Span) -> bool {
        self.local[source.index()]
            .references()
            .iter()
            .any(|reference| {
                reference.span() == span
                    && matches!(
                        reference.target(),
                        ReferenceTarget::External(_) | ReferenceTarget::ExternalOverloadSet(_)
                    )
            })
    }

    fn try_relative_static_path(
        &mut self,
        source: SourceUnitId,
        spans: &[Span],
        namespace: Namespace,
    ) -> Result<bool, CompilationUnitNameError> {
        let root_name = self
            .sources
            .slice(spans[0])
            .map_err(NameResolutionError::from)?;
        let Some(lookup) = self
            .lookup_file_binding(source, Namespace::Type, root_name)
            .or_else(|| self.builtin_root(root_name).map(Ok))
        else {
            return Ok(false);
        };
        let binding = match lookup {
            Ok(binding) => binding,
            Err(candidates) => {
                self.suppressed_unresolved[source.index()].insert(span_key(spans[0]));
                self.push_wildcard_ambiguity(spans[0], &candidates)?;
                return Ok(true);
            }
        };
        self.references.push(UnitNameReference::new(
            source,
            spans[0],
            Some(Namespace::Type),
            binding.target(),
        ));
        let root_declaration = binding.0.first().copied();
        let mut target = root_declaration
            .and_then(|id| self.declaration_symbols.get(&id))
            .copied();
        if !self.resolve_static_tail(source, spans, 1, namespace, root_declaration, &mut target)? {
            return Ok(true);
        }
        if namespace == Namespace::Value
            && let Some(type_decl) = root_declaration
            && self.is_object(type_decl)
            && let Some(Ok(value_binding)) =
                self.lookup_file_binding(source, Namespace::Value, root_name)
            && let [value_decl] = value_binding.0.as_slice()
        {
            let type_record = &self.index.declarations()[type_decl.index()];
            let value_record = &self.index.declarations()[value_decl.index()];
            if value_record.kind() == crate::name_resolution::SymbolKind::ObjectValue
                && value_record.source_unit() == type_record.source_unit()
                && value_record.root() == type_record.root()
            {
                self.references.push(UnitNameReference::new(
                    source,
                    spans[0],
                    Some(Namespace::Value),
                    value_binding.target(),
                ));
            }
        }
        for span in spans {
            self.suppressed_unresolved[source.index()].insert(span_key(*span));
        }
        Ok(true)
    }

    fn try_absolute_qualified_path(
        &mut self,
        source: SourceUnitId,
        spans: &[Span],
        namespace: Namespace,
        allow_type_fallback: bool,
    ) -> Result<(), CompilationUnitNameError> {
        let names = spans
            .iter()
            .map(|span| self.sources.slice(*span).map(str::to_owned))
            .collect::<Result<Vec<_>, _>>()
            .map_err(NameResolutionError::from)?;
        let Some((prefix_len, package)) = (1..names.len()).rev().find_map(|length| {
            self.package_ids
                .get(&names[..length])
                .copied()
                .map(|package| (length, package))
        }) else {
            return Ok(());
        };
        let terminal = &names[prefix_len];
        let remaining = &names[prefix_len + 1..];
        let mut selected_namespace = if remaining.is_empty() {
            namespace
        } else {
            Namespace::Type
        };
        let mut runtime_value_root = false;
        let binding = self
            .declarations
            .get(&(
                package,
                namespace_rank(selected_namespace),
                terminal.clone(),
            ))
            .cloned()
            .or_else(|| {
                (remaining.is_empty() && namespace == Namespace::Value && allow_type_fallback)
                    .then(|| {
                        self.declarations
                            .get(&(package, namespace_rank(Namespace::Type), terminal.clone()))
                            .cloned()
                    })
                    .flatten()
                    .inspect(|_| selected_namespace = Namespace::Type)
            })
            .or_else(|| {
                (!remaining.is_empty() && namespace == Namespace::Value)
                    .then(|| {
                        self.declarations
                            .get(&(package, namespace_rank(Namespace::Value), terminal.clone()))
                            .filter(|binding| {
                                binding.0.iter().all(|id| {
                                    matches!(
                                        self.index.declarations()[id.index()].kind(),
                                        crate::name_resolution::SymbolKind::Constant
                                            | crate::name_resolution::SymbolKind::Variable
                                    )
                                })
                            })
                            .cloned()
                    })
                    .flatten()
                    .inspect(|_| {
                        selected_namespace = Namespace::Value;
                        runtime_value_root = true;
                    })
            });
        let Some(binding) = binding else {
            self.replace_qualified_root_with_error(source, spans, prefix_len)?;
            return Ok(());
        };
        let visible = self.visible_binding(&binding, source);
        if visible.0.is_empty() {
            self.replace_qualified_root_with_invisible(source, spans, prefix_len, &binding)?;
            return Ok(());
        }
        for span in &spans[..prefix_len] {
            self.references.push(UnitNameReference::new(
                source,
                *span,
                None,
                UnitReferenceTarget::Package(package),
            ));
        }
        self.references.push(UnitNameReference::new(
            source,
            spans[prefix_len],
            Some(selected_namespace),
            visible.target(),
        ));
        if runtime_value_root {
            for span in &spans[..=prefix_len] {
                self.suppressed_unresolved[source.index()].insert(span_key(*span));
            }
            return Ok(());
        }
        let root_declaration = visible.0.first().copied();
        let mut target = root_declaration
            .and_then(|id| self.declaration_symbols.get(&id))
            .copied();
        if !self.resolve_static_tail(
            source,
            spans,
            prefix_len + 1,
            namespace,
            root_declaration,
            &mut target,
        )? {
            return Ok(());
        }
        if namespace == Namespace::Value
            && !remaining.is_empty()
            && let Some(type_decl) = root_declaration
            && self.is_object(type_decl)
            && let Some(value_binding) = self
                .declarations
                .get(&(package, namespace_rank(Namespace::Value), terminal.clone()))
                .cloned()
        {
            let visible_value = self.visible_binding(&value_binding, source);
            if let [value_decl] = visible_value.0.as_slice() {
                let type_record = &self.index.declarations()[type_decl.index()];
                let value_record = &self.index.declarations()[value_decl.index()];
                if value_record.kind() == crate::name_resolution::SymbolKind::ObjectValue
                    && value_record.source_unit() == type_record.source_unit()
                    && value_record.root() == type_record.root()
                {
                    self.references.push(UnitNameReference::new(
                        source,
                        spans[prefix_len],
                        Some(Namespace::Value),
                        visible_value.target(),
                    ));
                }
            }
        }
        for span in spans {
            self.suppressed_unresolved[source.index()].insert(span_key(*span));
        }
        Ok(())
    }

    fn resolve_static_tail(
        &mut self,
        source: SourceUnitId,
        spans: &[Span],
        tail_start: usize,
        namespace: Namespace,
        root_declaration: Option<DeclarationId>,
        target: &mut Option<UnitSymbolId>,
    ) -> Result<bool, CompilationUnitNameError> {
        for (offset, span) in spans[tail_start..].iter().enumerate() {
            let index = tail_start + offset;
            let member_namespace = if index + 1 == spans.len() {
                namespace
            } else {
                Namespace::Type
            };
            let member = self
                .sources
                .slice(*span)
                .map_err(NameResolutionError::from)?;
            let allow_direct = offset == 0
                && root_declaration.is_some_and(|declaration| self.is_object(declaration));
            if namespace == Namespace::Value && index + 1 < spans.len() {
                let value_members = target.map_or_else(Vec::new, |root| {
                    self.static_members(source, root, member, Namespace::Value, allow_direct, false)
                });
                if let [symbol] = value_members.as_slice()
                    && matches!(
                        self.local[symbol.source_unit().index()].symbols()[symbol.symbol().index()]
                            .kind(),
                        crate::name_resolution::SymbolKind::Constant
                            | crate::name_resolution::SymbolKind::EnumVariant
                    )
                {
                    self.references.push(UnitNameReference::new(
                        source,
                        *span,
                        Some(Namespace::Value),
                        UnitReferenceTarget::Symbol(*symbol),
                    ));
                    return Ok(true);
                }
            }
            let resolved = target.map_or_else(Vec::new, |root| {
                self.static_members(source, root, member, member_namespace, allow_direct, false)
            });
            if resolved.is_empty() || (index + 1 < spans.len() && resolved.len() != 1) {
                if resolved.is_empty() {
                    if allow_direct
                        && index + 1 == spans.len()
                        && member_namespace == Namespace::Value
                        && root_declaration
                            .is_some_and(|declaration| self.object_has_supertypes(declaration))
                    {
                        // Inherited interface members on a named singleton are resolved in Phase 2.
                        return Ok(true);
                    }
                    let private_members = target.map_or_else(Vec::new, |root| {
                        self.static_members(
                            source,
                            root,
                            member,
                            member_namespace,
                            allow_direct,
                            true,
                        )
                    });
                    if !private_members.is_empty() {
                        self.replace_qualified_root_with_private_member(
                            source,
                            spans,
                            index,
                            &private_members,
                        )?;
                        return Ok(false);
                    }
                }
                self.replace_qualified_root_with_error(source, spans, index)?;
                return Ok(false);
            }
            let reference_target = if resolved.len() == 1 {
                UnitReferenceTarget::Symbol(resolved[0])
            } else {
                UnitReferenceTarget::Symbols(resolved.clone())
            };
            self.references.push(UnitNameReference::new(
                source,
                *span,
                Some(member_namespace),
                reference_target,
            ));
            *target = (resolved.len() == 1).then_some(resolved[0]);
        }
        Ok(true)
    }

    fn static_members(
        &self,
        caller: SourceUnitId,
        root: UnitSymbolId,
        name: &str,
        namespace: Namespace,
        allow_direct: bool,
        include_private: bool,
    ) -> Vec<UnitSymbolId> {
        let resolution = &self.local[root.source_unit().index()];
        if let Some(case) = resolution.enum_cases().iter().find(|case| {
            if case.root() != root.symbol() {
                return false;
            }
            let symbol = match namespace {
                Namespace::Type => case.type_symbol(),
                Namespace::Value => case.value_symbol(),
            };
            resolution
                .symbols()
                .get(symbol.index())
                .is_some_and(|symbol| symbol.name() == name)
        }) {
            let symbol = match namespace {
                Namespace::Type => case.type_symbol(),
                Namespace::Value => case.value_symbol(),
            };
            return vec![UnitSymbolId::new(root.source_unit(), symbol)];
        }
        let Some(root_symbol) = resolution.symbols().get(root.symbol().index()) else {
            return Vec::new();
        };
        let Some(classifier_scope) = resolution.scopes().iter().find(|scope| {
            scope.kind() == ScopeKind::Classifier
                && scope.span().is_some_and(|span| {
                    span.start() <= root_symbol.span().start()
                        && span.end() >= root_symbol.span().end()
                })
        }) else {
            return Vec::new();
        };
        let mut scopes = Vec::new();
        if allow_direct {
            scopes.push(classifier_scope.id());
        }
        scopes.extend(
            resolution
                .scopes()
                .iter()
                .filter(|scope| {
                    scope.kind() == ScopeKind::Companion
                        && scope.span().is_some_and(|span| {
                            classifier_scope.span().is_some_and(|classifier_span| {
                                classifier_span.start() <= span.start()
                                    && classifier_span.end() >= span.end()
                            })
                        })
                })
                .map(|scope| scope.id()),
        );
        resolution
            .symbols()
            .iter()
            .filter(|symbol| {
                scopes.contains(&symbol.scope())
                    && symbol.namespace() == namespace
                    && symbol.name() == name
            })
            .map(|symbol| UnitSymbolId::new(root.source_unit(), symbol.id()))
            .filter(|symbol| include_private || self.static_symbol_visible(caller, *symbol))
            .collect()
    }

    fn static_symbol_visible(&self, caller: SourceUnitId, symbol: UnitSymbolId) -> bool {
        match self.static_visibility(symbol) {
            Some(VisibilityModifier::Internal(_)) => {
                let units = self.index.source_units();
                units[caller.index()].project_name()
                    == units[symbol.source_unit().index()].project_name()
            }
            // The established private associated constant diagnostic belongs to Phase 2 (L0154).
            Some(VisibilityModifier::Private(_)) => {
                self.local[symbol.source_unit().index()].symbols()[symbol.symbol().index()].kind()
                    == crate::name_resolution::SymbolKind::Constant
            }
            _ => true,
        }
    }

    fn static_visibility(&self, symbol: UnitSymbolId) -> Option<VisibilityModifier> {
        let source_unit = symbol.source_unit();
        let resolution = &self.local[source_unit.index()];
        let symbol = resolution.symbols().get(symbol.symbol().index())?;
        let ast = self.inputs[source_unit.index()].ast();
        for (_, node) in ast.items().iter() {
            let Item::Modified {
                modifiers,
                declaration,
            } = node.payload()
            else {
                continue;
            };
            let Ok(item) = ast.items().get(*declaration) else {
                continue;
            };
            if item_name_span(item.payload()) == Some(symbol.span()) {
                return modifiers.visibility;
            }
        }
        None
    }

    fn object_classifier(
        &self,
        declaration: DeclarationId,
    ) -> Option<&crate::parser::ClassifierDeclaration> {
        let declaration = &self.index.declarations()[declaration.index()];
        let ast = self.inputs[declaration.source_unit().index()].ast();
        let mut item = ast.items().get(declaration.root()).ok()?.payload();
        while let Item::Modified {
            declaration: inner, ..
        } = item
        {
            item = ast.items().get(*inner).ok()?.payload();
        }
        match item {
            Item::Classifier(classifier)
                if matches!(classifier.kind, ClassifierKind::Object { .. }) =>
            {
                Some(classifier)
            }
            _ => None,
        }
    }

    fn is_object(&self, declaration: DeclarationId) -> bool {
        self.object_classifier(declaration).is_some()
    }

    fn object_has_supertypes(&self, declaration: DeclarationId) -> bool {
        self.object_classifier(declaration)
            .is_some_and(|classifier| !classifier.supertypes.is_empty())
    }

    fn replace_qualified_root_with_invisible(
        &mut self,
        source: SourceUnitId,
        spans: &[Span],
        failed: usize,
        binding: &DeclarationBinding,
    ) -> Result<(), CompilationUnitNameError> {
        self.suppressed_unresolved[source.index()].insert(span_key(spans[0]));
        self.references.push(UnitNameReference::new(
            source,
            spans[failed],
            None,
            UnitReferenceTarget::Unresolved,
        ));
        let code = self.inaccessible_declaration_code(source, binding.0.iter().copied());
        let message = if code == codes::INDIRECT_PROJECT_REFERENCE {
            "qualified target belongs to a project that is not a direct dependency; add it to [dependencies]"
        } else {
            "qualified target is not visible"
        };
        let mut diagnostic = self.new_diagnostic(code, message, spans[failed])?;
        for declaration in &binding.0 {
            diagnostic.add_label(
                self.sources,
                self.index.declarations()[declaration.index()].name_span(),
                self.inaccessible_declaration_label(*declaration),
            )?;
        }
        self.diagnostics.push(diagnostic);
        Ok(())
    }

    fn replace_qualified_root_with_private_member(
        &mut self,
        source: SourceUnitId,
        spans: &[Span],
        failed: usize,
        members: &[UnitSymbolId],
    ) -> Result<(), CompilationUnitNameError> {
        self.suppressed_unresolved[source.index()].insert(span_key(spans[0]));
        self.references.push(UnitNameReference::new(
            source,
            spans[failed],
            None,
            UnitReferenceTarget::Unresolved,
        ));
        let internal = members.iter().any(|member| {
            matches!(
                self.static_visibility(*member),
                Some(VisibilityModifier::Internal(_))
            )
        });
        let (code, message, label) = if internal {
            (
                codes::INVISIBLE_IMPORT_TARGET,
                "member is internal to its declaring project",
                "member declared here",
            )
        } else {
            (
                codes::UNRESOLVED_NAME,
                "member is private to its declaring classifier",
                "private member declared here",
            )
        };
        let mut diagnostic = self.new_diagnostic(code, message, spans[failed])?;
        for member in members {
            let span =
                self.local[member.source_unit().index()].symbols()[member.symbol().index()].span();
            diagnostic.add_label(self.sources, span, label)?;
        }
        self.diagnostics.push(diagnostic);
        Ok(())
    }

    fn replace_qualified_root_with_error(
        &mut self,
        source: SourceUnitId,
        spans: &[Span],
        failed: usize,
    ) -> Result<(), CompilationUnitNameError> {
        self.suppressed_unresolved[source.index()].insert(span_key(spans[0]));
        self.references.push(UnitNameReference::new(
            source,
            spans[failed],
            None,
            UnitReferenceTarget::Unresolved,
        ));
        self.push_diagnostic(
            codes::UNRESOLVED_NAME,
            "unresolved qualified name",
            spans[failed],
        )
    }
}

fn item_name_span(item: &Item) -> Option<Span> {
    let marker = match item {
        Item::Variable { name, .. } | Item::Constant { name, .. } | Item::Function { name, .. } => {
            *name
        }
        Item::Classifier(classifier) => classifier.name,
        Item::Error | Item::Companion(_) | Item::Modified { .. } | Item::Deinit { .. } => {
            return None;
        }
    };
    match marker {
        NameMarker::Present(span) => Some(span),
        NameMarker::Missing(_) | NameMarker::Error(_) => None,
    }
}

fn flatten_member_path(ast: &SyntaxAst, mut expression: ExpressionId) -> Option<Vec<Span>> {
    let mut tail = Vec::new();
    loop {
        let node = ast.expressions().get(expression).ok()?;
        match node.payload() {
            Expression::Member {
                receiver,
                name_span,
                safe: false,
                ..
            } => {
                tail.push(*name_span);
                expression = *receiver;
            }
            Expression::Name => {
                tail.push(node.span());
                tail.reverse();
                return Some(tail);
            }
            _ => return None,
        }
    }
}
