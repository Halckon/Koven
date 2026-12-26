//! 既有名称/类型事实到 source-local definition target 的确定性索引。

use std::{collections::BTreeMap, error::Error, fmt};

use lang_frontend::{
    ast::{AstError, ExpressionId},
    name_resolution::{
        CompilationUnitNames, DeclarationId, SourceUnitId, SymbolKind, UnitNameReference,
        UnitReferenceTarget, UnitSymbolId,
    },
    parser::{Expression, ParsedFile, SyntaxAst},
    source::{SourceMap, Span},
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, CompilationUnitTypes, NominalKind,
        UnitCallTarget, UnitCallableSignature, UnitCallableTarget, UnitExpressionId, UnitTypeId,
        UnitTypeKind,
    },
};

use crate::rename::{RenameError, span_slice};

/// 一次已校验共享重载与显式别名边界的重命名计划。
pub(crate) struct RenamePlan {
    pub(crate) target_keys: Vec<(SourceUnitId, usize, usize)>,
    pub(crate) occurrences: Vec<UnitDefinitionTarget>,
}

type TargetKey = (SourceUnitId, usize, usize);

/// compilation-unit reference facts 到跨 source definition target 的确定性索引。
pub(crate) struct UnitDefinitionIndex {
    entries: Vec<UnitDefinitionEntry>,
    override_links: Vec<(TargetKey, TargetKey)>,
    non_renamable_targets: Vec<TargetKey>,
    /// 可经 `receiver.name` 引用的声明，按 key 有序。
    member_targets: Vec<TargetKey>,
    /// 可能引用源码声明却没有目标的成员访问名称。
    unresolved_members: Vec<Span>,
    /// 按名称选择的入口函数，改名会让程序失去入口。
    entry_points: Vec<TargetKey>,
}

struct UnitDefinitionEntry {
    source_unit: SourceUnitId,
    reference: Span,
    targets: Vec<UnitDefinitionTarget>,
}

/// 一个带 source-unit identity 的跨文件 definition target。
#[derive(Clone, Copy)]
pub(crate) struct UnitDefinitionTarget {
    pub(crate) source_unit: SourceUnitId,
    pub(crate) span: Span,
}

impl UnitDefinitionIndex {
    pub(crate) fn build(
        parsed: &[ParsedFile],
        names: &CompilationUnitNames,
        typed: Option<&CompilationUnitTypes>,
    ) -> Result<Self, DefinitionIndexError> {
        let mut entries = BTreeMap::<TargetKey, (Span, Vec<UnitDefinitionTarget>)>::new();
        let mut override_links: Vec<(TargetKey, TargetKey)> = Vec::new();
        let mut non_renamable_targets: Vec<TargetKey> = Vec::new();

        for declaration in names.index().declarations() {
            merge_unit_targets(
                &mut entries,
                declaration.source_unit(),
                declaration.name_span(),
                [UnitDefinitionTarget {
                    source_unit: declaration.source_unit(),
                    span: declaration.name_span(),
                }],
            );
        }
        for source in names.source_units() {
            for symbol in source.resolution().symbols() {
                if symbol.is_synthetic() {
                    continue;
                }
                merge_unit_targets(
                    &mut entries,
                    source.source_unit(),
                    symbol.span(),
                    [UnitDefinitionTarget {
                        source_unit: source.source_unit(),
                        span: symbol.span(),
                    }],
                );
            }
        }
        for reference in names.references() {
            merge_unit_targets(
                &mut entries,
                reference.source_unit(),
                reference.span(),
                unit_reference_targets(names, reference)?,
            );
        }

        if let Some(typed) = typed {
            for call in typed.calls() {
                let Some(target) = unit_call_target(names, call.target())? else {
                    continue;
                };
                let expression = call.expression();
                let source = parsed_for_source(parsed, names, expression.source_unit())?;
                if let Some(reference) = call_reference_span(source.ast(), expression.expression())?
                {
                    replace_unit_targets(
                        &mut entries,
                        expression.source_unit(),
                        reference,
                        [target],
                    );
                }
                if let Some(callable) = callable_signature_for_target(typed, call.target())
                    && let Ok(expr_node) = source.ast().expressions().get(expression.expression())
                    && let Expression::Call { arguments, .. } = expr_node.payload()
                {
                    for arg in call.arguments() {
                        if let Some(named) = arguments
                            .get(arg.argument_index())
                            .and_then(|item| item.named_prefix)
                            && let Some(param_sym) = callable
                                .parameters()
                                .get(arg.parameter_index())
                                .and_then(|param| param.symbol())
                        {
                            replace_unit_targets(
                                &mut entries,
                                expression.source_unit(),
                                named.name_span,
                                [unit_symbol_target(names, param_sym)?],
                            );
                        }
                    }
                }
            }
            for construction in typed.constructions() {
                let expression = construction.expression();
                let source = parsed_for_source(parsed, names, expression.source_unit())?;
                if let Ok(expr_node) = source.ast().expressions().get(expression.expression())
                    && let Expression::Call { arguments, .. } = expr_node.payload()
                {
                    for arg in construction.arguments() {
                        if let Some(named) = arguments
                            .get(arg.evaluation_index())
                            .and_then(|item| item.named_prefix)
                            && let Some(param_sym) = arg.parameter_symbol()
                        {
                            replace_unit_targets(
                                &mut entries,
                                expression.source_unit(),
                                named.name_span,
                                [unit_symbol_target(names, param_sym)?],
                            );
                        }
                    }
                }
            }
            for projection in typed.aggregate_projections() {
                let expression = projection.expression();
                let source = parsed_for_source(parsed, names, expression.source_unit())?;
                if let Some(reference) = member_name_span(source.ast(), expression.expression())? {
                    replace_unit_targets(
                        &mut entries,
                        expression.source_unit(),
                        reference,
                        [unit_symbol_target(names, projection.field())?],
                    );
                }
            }
            for safe in typed.safe_members() {
                let expression = safe.expression();
                let source = parsed_for_source(parsed, names, expression.source_unit())?;
                if let Some(reference) = member_name_span(source.ast(), expression.expression())? {
                    replace_unit_targets(
                        &mut entries,
                        expression.source_unit(),
                        reference,
                        [unit_symbol_target(names, safe.field())?],
                    );
                }
            }
            let embedded = names.builtin_display_source();
            for decl in typed.signatures().declarations() {
                if let Some(callable) = decl.callable() {
                    index_callable_result_source(&mut entries, names, callable)?;
                }
                if let Some(nominal) = decl.nominal() {
                    for member in nominal
                        .members()
                        .iter()
                        .chain(nominal.companion_members().iter())
                    {
                        index_callable_result_source(&mut entries, names, member)?;
                    }
                    for over in nominal.static_dispatch_overrides() {
                        push_override_link(
                            &mut override_links,
                            &mut non_renamable_targets,
                            names,
                            embedded,
                            over.requirement(),
                            over.implementation(),
                        )?;
                    }
                    if nominal.kind() == NominalKind::Interface {
                        for &iface_ty in nominal.interfaces() {
                            let Some(UnitTypeKind::Nominal {
                                declaration: iface_id,
                                arguments: iface_args,
                            }) = typed.types().get(iface_ty)
                            else {
                                continue;
                            };
                            let Some(iface_nominal) = typed
                                .signatures()
                                .declaration(*iface_id)
                                .and_then(|s| s.nominal())
                            else {
                                continue;
                            };
                            let iface_subst = [crate::ide_features::nominal_type_substitutions(
                                iface_nominal,
                                iface_args,
                            )];
                            for sub_member in nominal.members() {
                                let sub_key = crate::signature_help::callable_signature_key(
                                    sub_member,
                                    typed,
                                    names,
                                    &[],
                                );
                                for base_member in iface_nominal.members() {
                                    if sub_member.name() == base_member.name()
                                        && sub_key
                                            == crate::signature_help::callable_signature_key(
                                                base_member,
                                                typed,
                                                names,
                                                &iface_subst,
                                            )
                                    {
                                        push_override_link(
                                            &mut override_links,
                                            &mut non_renamable_targets,
                                            names,
                                            embedded,
                                            base_member.target(),
                                            sub_member.target(),
                                        )?;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            for plan in typed.signatures().delegations() {
                for forwarder in plan.forwarders() {
                    if let Some(imp) = forwarder.implementation() {
                        push_override_link(
                            &mut override_links,
                            &mut non_renamable_targets,
                            names,
                            embedded,
                            forwarder.requirement(),
                            imp.target(),
                        )?;
                    }
                }
            }
        }

        let embedded = names.builtin_display_source();
        let member_targets = collect_member_targets(names, typed)?;
        let unresolved_members = typed.map_or_else(Vec::new, |typed| {
            collect_unresolved_members(parsed, names, typed, &entries)
        });
        override_links.sort_unstable();
        override_links.dedup();
        non_renamable_targets.sort_unstable();
        non_renamable_targets.dedup();
        let entries = entries
            .into_iter()
            .filter_map(|((source_unit, _, _), (reference, mut targets))| {
                targets.retain(|target| Some(target.span.source_id()) != embedded);
                targets.sort_by_key(|target| {
                    (target.source_unit, target.span.start(), target.span.end())
                });
                targets.dedup_by_key(|target| {
                    (target.source_unit, target.span.start(), target.span.end())
                });
                (!targets.is_empty()).then_some(UnitDefinitionEntry {
                    source_unit,
                    reference,
                    targets,
                })
            })
            .collect();
        Ok(Self {
            entries,
            override_links,
            non_renamable_targets,
            member_targets,
            unresolved_members,
            entry_points: typed
                .map(|typed| crate::entry_point::entry_points(names, typed))
                .unwrap_or_default(),
        })
    }

    pub(crate) fn targets_at(
        &self,
        source_unit: SourceUnitId,
        offset: usize,
    ) -> &[UnitDefinitionTarget] {
        self.entries
            .iter()
            .filter(|entry| {
                entry.source_unit == source_unit
                    && crate::definition_kernel::span_strictly_contains(
                        entry.reference.start(),
                        entry.reference.end(),
                        offset,
                    )
            })
            .min_by_key(|entry| entry.reference.len())
            .map_or(&[], |entry| entry.targets.as_slice())
    }

    /// 遍历单个 `source_unit` 内的全部定义与引用映射（供语义高亮使用）。
    pub(crate) fn entries_in_unit(
        &self,
        source_unit: SourceUnitId,
    ) -> impl Iterator<Item = (Span, &[UnitDefinitionTarget])> {
        self.entries
            .iter()
            .filter(move |entry| entry.source_unit == source_unit)
            .map(|entry| (entry.reference, entry.targets.as_slice()))
    }

    pub(crate) fn entry_at(
        &self,
        source_unit: SourceUnitId,
        offset: usize,
    ) -> Option<(Span, &[UnitDefinitionTarget])> {
        let strict = self
            .entries
            .iter()
            .filter(|entry| {
                entry.source_unit == source_unit
                    && crate::definition_kernel::span_strictly_contains(
                        entry.reference.start(),
                        entry.reference.end(),
                        offset,
                    )
            })
            .min_by_key(|entry| entry.reference.len());
        let entry = strict.or_else(|| {
            self.entries
                .iter()
                .filter(|entry| {
                    entry.source_unit == source_unit
                        && crate::definition_kernel::span_at_right_boundary(
                            entry.reference.start(),
                            entry.reference.end(),
                            offset,
                        )
                })
                .min_by_key(|entry| entry.reference.len())
        })?;
        Some((entry.reference, entry.targets.as_slice()))
    }

    fn expand_override_targets(&self, target_keys: &mut Vec<TargetKey>) {
        let mut expanded = true;
        while expanded {
            expanded = false;
            for &(lhs, rhs) in &self.override_links {
                let has_lhs = target_keys.contains(&lhs);
                let has_rhs = target_keys.contains(&rhs);
                if has_lhs && !has_rhs {
                    target_keys.push(rhs);
                    expanded = true;
                } else if has_rhs && !has_lhs {
                    target_keys.push(lhs);
                    expanded = true;
                }
            }
        }
        target_keys.sort_unstable();
        target_keys.dedup();
    }

    pub(crate) fn references_at(
        &self,
        source_unit: SourceUnitId,
        offset: usize,
        include_declaration: bool,
    ) -> Vec<UnitDefinitionTarget> {
        let Some((_, targets)) = self.entry_at(source_unit, offset) else {
            return Vec::new();
        };
        let mut target_keys: Vec<TargetKey> = targets
            .iter()
            .map(|t| (t.source_unit, t.span.start(), t.span.end()))
            .collect();
        self.expand_override_targets(&mut target_keys);
        let mut refs = Vec::new();
        for entry in &self.entries {
            let matches_target = entry.targets.iter().any(|t| {
                let key = (t.source_unit, t.span.start(), t.span.end());
                target_keys.contains(&key)
            });
            if !matches_target {
                continue;
            }
            let entry_key = (
                entry.source_unit,
                entry.reference.start(),
                entry.reference.end(),
            );
            if !crate::definition_kernel::should_include_reference(
                include_declaration,
                target_keys.contains(&entry_key),
            ) {
                continue;
            }
            refs.push(UnitDefinitionTarget {
                source_unit: entry.source_unit,
                span: entry.reference,
            });
        }
        refs.sort_by_key(|item| (item.source_unit, item.span.start(), item.span.end()));
        refs.dedup_by_key(|item| (item.source_unit, item.span.start(), item.span.end()));
        refs
    }

    /// 计算安全的重命名计划：拒绝通过显式别名发起的重命名，拒绝破坏共享重载导入的局部重载重命名，
    /// 并过滤掉拼写不同于原声明名的别名调用点。
    pub(crate) fn plan_rename_at(
        &self,
        source_unit: SourceUnitId,
        offset: usize,
        sources: &SourceMap,
    ) -> Result<Option<RenamePlan>, RenameError> {
        let Some((cursor_span, targets)) = self.entry_at(source_unit, offset) else {
            return Ok(None);
        };
        match crate::definition_kernel::classify_rename_target_arity(targets.len()) {
            crate::definition_kernel::RenameTargetArity::Empty => return Ok(None),
            crate::definition_kernel::RenameTargetArity::SharedOverload => {
                return Err(RenameError::SharedOverloadReference);
            }
            crate::definition_kernel::RenameTargetArity::Single => {}
        }
        let Some(cursor_text) = span_slice(sources, cursor_span) else {
            return Ok(None);
        };
        if targets.iter().any(|t| {
            span_slice(sources, t.span)
                .is_none_or(|text| !crate::rename::is_valid_rename_identifier(text))
        }) {
            return Ok(None);
        }
        if !targets
            .iter()
            .all(|t| span_slice(sources, t.span) == Some(cursor_text))
        {
            return Err(RenameError::AliasReference);
        }

        let mut target_keys: Vec<TargetKey> = targets
            .iter()
            .map(|t| (t.source_unit, t.span.start(), t.span.end()))
            .collect();
        if target_keys
            .iter()
            .any(|key| self.entry_points.contains(key))
        {
            return Err(RenameError::EntryPoint);
        }
        self.expand_override_targets(&mut target_keys);
        if target_keys
            .iter()
            .any(|key| self.non_renamable_targets.binary_search(key).is_ok())
        {
            return Ok(None);
        }
        // 没有目标的同名访问可能正是该声明的引用；漏改会静默破坏程序，只能拒绝。
        if target_keys
            .iter()
            .any(|key| self.member_targets.binary_search(key).is_ok())
            && self
                .unresolved_members
                .iter()
                .any(|&span| span_slice(sources, span) == Some(cursor_text))
        {
            return Err(RenameError::IncompleteAnalysis);
        }
        let mut occurrences = Vec::new();
        for entry in &self.entries {
            let intersects = entry.targets.iter().any(|t| {
                let key = (t.source_unit, t.span.start(), t.span.end());
                target_keys.contains(&key)
            });
            if !intersects {
                continue;
            }
            // If an entry references additional targets outside our rename set (e.g. `import lib.pick`
            // importing multiple overloads while renaming only one overload), refuse to rewrite it.
            let has_other_targets = entry.targets.iter().any(|t| {
                let key = (t.source_unit, t.span.start(), t.span.end());
                !target_keys.contains(&key)
            });
            if has_other_targets {
                return Err(RenameError::SharedOverloadReference);
            }
            // Skip alias usages whose source spelling differs from the original declaration name.
            if span_slice(sources, entry.reference) != Some(cursor_text) {
                continue;
            }
            occurrences.push(UnitDefinitionTarget {
                source_unit: entry.source_unit,
                span: entry.reference,
            });
        }
        occurrences.sort_by_key(|item| (item.source_unit, item.span.start(), item.span.end()));
        occurrences.dedup_by_key(|item| (item.source_unit, item.span.start(), item.span.end()));
        Ok(Some(RenamePlan {
            target_keys,
            occurrences,
        }))
    }
}

/// 收集字段、方法、enum case 与扩展等可用成员语法引用的声明；局部变量和参数不在其中。
fn collect_member_targets(
    names: &CompilationUnitNames,
    typed: Option<&CompilationUnitTypes>,
) -> Result<Vec<TargetKey>, DefinitionIndexError> {
    let mut keys = Vec::new();
    for source in names.source_units() {
        for symbol in source.resolution().symbols() {
            if matches!(symbol.kind(), SymbolKind::Field | SymbolKind::EnumVariant) {
                keys.push((
                    source.source_unit(),
                    symbol.span().start(),
                    symbol.span().end(),
                ));
            }
        }
    }
    for declaration in typed
        .into_iter()
        .flat_map(|typed| typed.signatures().declarations())
    {
        let members = declaration.nominal().into_iter().flat_map(|nominal| {
            nominal
                .members()
                .iter()
                .chain(nominal.companion_members().iter())
        });
        let extension = declaration
            .callable()
            .filter(|callable| callable.receiver().is_some());
        for callable in members.chain(extension) {
            let target = unit_callable_target(names, callable.target())?;
            keys.push((target.source_unit, target.span.start(), target.span.end()));
        }
    }
    keys.sort_unstable();
    keys.dedup();
    Ok(keys)
}

/// 收集没有定义目标、又不能证明与源码声明无关的成员访问与 callable 引用。
/// 调用有误（实参、可空性）或 receiver 类型未知时都没有目标；只有内建类型与包 receiver 可以排除。
fn collect_unresolved_members(
    parsed: &[ParsedFile],
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    entries: &BTreeMap<TargetKey, (Span, Vec<UnitDefinitionTarget>)>,
) -> Vec<Span> {
    let mut unresolved = Vec::new();
    for (source, file) in names.index().source_units().iter().zip(parsed) {
        let unit = source.id();
        for (_, node) in file.ast().expressions().iter() {
            let (receiver, name_span) = match node.payload() {
                Expression::Member {
                    receiver,
                    name_span,
                    ..
                }
                | Expression::CallableReference {
                    receiver: Some(receiver),
                    name_span,
                    ..
                } => (Some(*receiver), *name_span),
                Expression::SuperMember { name_span, .. } => (None, *name_span),
                _ => continue,
            };
            let key = (unit, name_span.start(), name_span.end());
            if entries
                .get(&key)
                .is_some_and(|(_, targets)| !targets.is_empty())
            {
                continue;
            }
            let unrelated = receiver.is_some_and(|receiver| {
                match typed.expression_type(UnitExpressionId::new(unit, receiver)) {
                    Some(ty) => is_builtin_receiver(names, typed, ty),
                    // 类型名与包名没有表达式类型，按名称解析结果判断。
                    None => file
                        .ast()
                        .expressions()
                        .get(receiver)
                        .is_ok_and(|node| names_builtin_or_package(names, unit, node.span())),
                }
            });
            if !unrelated {
                unresolved.push(name_span);
            }
        }
    }
    unresolved
}

/// receiver 是否为内建类型；内嵌标准库声明的名义类型也算内建。
fn is_builtin_receiver(
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
    ty: UnitTypeId,
) -> bool {
    match typed.types().get(ty) {
        Some(UnitTypeKind::Nullable(inner)) => is_builtin_receiver(names, typed, *inner),
        Some(UnitTypeKind::Nominal { declaration, .. }) => is_embedded(names, *declaration),
        Some(
            UnitTypeKind::Builtin(_)
            | UnitTypeKind::Function { .. }
            | UnitTypeKind::Intrinsic { .. }
            | UnitTypeKind::Capability(_)
            | UnitTypeKind::IntegerLiteral(_),
        ) => true,
        _ => false,
    }
}

fn is_embedded(names: &CompilationUnitNames, declaration: DeclarationId) -> bool {
    names.index().declarations().iter().any(|item| {
        item.id() == declaration
            && Some(item.name_span().source_id()) == names.builtin_display_source()
    })
}

/// receiver 末段是否解析到包、外部名称或内建类型名。
fn names_builtin_or_package(
    names: &CompilationUnitNames,
    unit: SourceUnitId,
    receiver: Span,
) -> bool {
    names.references().iter().any(|reference| {
        reference.source_unit() == unit
            && receiver.start() <= reference.span().start()
            && reference.span().end() == receiver.end()
            && match reference.target() {
                UnitReferenceTarget::Declaration(declaration) => is_embedded(names, *declaration),
                UnitReferenceTarget::Package(_) | UnitReferenceTarget::External(_) => true,
                _ => false,
            }
    })
}

fn index_callable_result_source(
    entries: &mut BTreeMap<(SourceUnitId, usize, usize), (Span, Vec<UnitDefinitionTarget>)>,
    names: &CompilationUnitNames,
    callable: &UnitCallableSignature,
) -> Result<(), DefinitionIndexError> {
    let (origin, source_span) = match callable.result_source() {
        CallableResultSource::Borrow(contract) => (contract.origin(), contract.source_span()),
        CallableResultSource::Carrier(contract) if contract.from_span().is_some() => {
            (contract.origin(), contract.source_span())
        }
        _ => return Ok(()),
    };
    let BorrowReturnOrigin::Parameter(param_index) = origin else {
        return Ok(());
    };
    if let Some(param_sym) = callable
        .parameters()
        .get(param_index)
        .and_then(|param| param.symbol())
    {
        replace_unit_targets(
            entries,
            param_sym.source_unit(),
            source_span,
            [unit_symbol_target(names, param_sym)?],
        );
    }
    Ok(())
}

fn push_override_link(
    links: &mut Vec<(TargetKey, TargetKey)>,
    non_renamable_targets: &mut Vec<TargetKey>,
    names: &CompilationUnitNames,
    embedded: Option<lang_frontend::source::SourceId>,
    requirement: UnitCallableTarget,
    implementation: UnitCallableTarget,
) -> Result<(), DefinitionIndexError> {
    let req = unit_callable_target(names, requirement)?;
    let imp = unit_callable_target(names, implementation)?;
    let req_embedded = Some(req.span.source_id()) == embedded;
    let imp_embedded = Some(imp.span.source_id()) == embedded;
    let req_key = (req.source_unit, req.span.start(), req.span.end());
    let imp_key = (imp.source_unit, imp.span.start(), imp.span.end());
    if req_embedded || imp_embedded {
        if !imp_embedded {
            non_renamable_targets.push(imp_key);
        }
        if !req_embedded {
            non_renamable_targets.push(req_key);
        }
        return Ok(());
    }
    if req_key != imp_key {
        links.push((req_key, imp_key));
    }
    Ok(())
}

fn unit_callable_target(
    names: &CompilationUnitNames,
    target: UnitCallableTarget,
) -> Result<UnitDefinitionTarget, DefinitionIndexError> {
    match target {
        UnitCallableTarget::Declaration(declaration) => unit_declaration_target(names, declaration),
        UnitCallableTarget::Symbol(symbol) => unit_symbol_target(names, symbol),
    }
}

pub(crate) fn callable_signature_for_target(
    typed: &CompilationUnitTypes,
    target: UnitCallTarget,
) -> Option<&lang_frontend::type_checking::UnitCallableSignature> {
    match target {
        UnitCallTarget::Declaration(decl_id) => typed
            .signatures()
            .declaration(decl_id)
            .and_then(|decl| decl.callable()),
        UnitCallTarget::Symbol(sym_id) => {
            for decl in typed.signatures().declarations() {
                if let Some(callable) = decl.callable()
                    && callable.target() == UnitCallableTarget::Symbol(sym_id)
                {
                    return Some(callable);
                }
                if let Some(nominal) = decl.nominal() {
                    for member in nominal
                        .members()
                        .iter()
                        .chain(nominal.companion_members().iter())
                    {
                        if member.target() == UnitCallableTarget::Symbol(sym_id) {
                            return Some(member);
                        }
                    }
                }
            }
            None
        }
        UnitCallTarget::External(_) | UnitCallTarget::FunctionValue => None,
    }
}

fn unit_reference_targets(
    names: &CompilationUnitNames,
    reference: &UnitNameReference,
) -> Result<Vec<UnitDefinitionTarget>, DefinitionIndexError> {
    Ok(match reference.target() {
        UnitReferenceTarget::Declaration(declaration) => {
            vec![unit_declaration_target(names, *declaration)?]
        }
        UnitReferenceTarget::OverloadSet(declarations) => declarations
            .iter()
            .map(|declaration| unit_declaration_target(names, *declaration))
            .collect::<Result<_, _>>()?,
        UnitReferenceTarget::Symbol(symbol) => vec![unit_symbol_target(names, *symbol)?],
        UnitReferenceTarget::Symbols(symbols) => symbols
            .iter()
            .map(|symbol| unit_symbol_target(names, *symbol))
            .collect::<Result<_, _>>()?,
        UnitReferenceTarget::LaterLocal(span) => vec![UnitDefinitionTarget {
            source_unit: reference.source_unit(),
            span: *span,
        }],
        UnitReferenceTarget::Package(_)
        | UnitReferenceTarget::External(_)
        | UnitReferenceTarget::ExternalOverloadSet(_)
        | UnitReferenceTarget::Unresolved => Vec::new(),
    })
}

fn unit_call_target(
    names: &CompilationUnitNames,
    target: UnitCallTarget,
) -> Result<Option<UnitDefinitionTarget>, DefinitionIndexError> {
    Ok(match target {
        UnitCallTarget::Declaration(declaration) => {
            Some(unit_declaration_target(names, declaration)?)
        }
        UnitCallTarget::Symbol(symbol) => Some(unit_symbol_target(names, symbol)?),
        UnitCallTarget::External(_) | UnitCallTarget::FunctionValue => None,
    })
}

fn unit_declaration_target(
    names: &CompilationUnitNames,
    declaration: DeclarationId,
) -> Result<UnitDefinitionTarget, DefinitionIndexError> {
    let declaration = names
        .index()
        .declarations()
        .get(declaration.index())
        .filter(|candidate| candidate.id() == declaration)
        .ok_or(DefinitionIndexError::InvalidDeclaration(declaration))?;
    Ok(UnitDefinitionTarget {
        source_unit: declaration.source_unit(),
        span: declaration.name_span(),
    })
}

fn unit_symbol_target(
    names: &CompilationUnitNames,
    symbol: UnitSymbolId,
) -> Result<UnitDefinitionTarget, DefinitionIndexError> {
    let source = names
        .source_units()
        .get(symbol.source_unit().index())
        .filter(|source| source.source_unit() == symbol.source_unit())
        .ok_or(DefinitionIndexError::InvalidUnitSymbol(symbol))?;
    let local = source
        .resolution()
        .symbols()
        .get(symbol.symbol().index())
        .filter(|candidate| candidate.id() == symbol.symbol())
        .ok_or(DefinitionIndexError::InvalidUnitSymbol(symbol))?;
    Ok(UnitDefinitionTarget {
        source_unit: symbol.source_unit(),
        span: local.span(),
    })
}

fn parsed_for_source<'a>(
    parsed: &'a [ParsedFile],
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
) -> Result<&'a ParsedFile, DefinitionIndexError> {
    let indexed = names
        .index()
        .source_units()
        .get(source_unit.index())
        .filter(|source| source.id() == source_unit)
        .ok_or(DefinitionIndexError::InvalidSourceUnit(source_unit))?;
    parsed
        .get(source_unit.index())
        .filter(|source| source.source_id() == indexed.source_id())
        .ok_or(DefinitionIndexError::InvalidSourceUnit(source_unit))
}

fn call_reference_span(
    ast: &SyntaxAst,
    expression: ExpressionId,
) -> Result<Option<Span>, AstError> {
    match ast.expressions().get(expression)?.payload() {
        Expression::Call { callee, .. } => identifier_span(ast, *callee),
        // 扩展属性读取的调用描述符锚定在 Member 表达式上。
        Expression::Member { name_span, .. } => Ok(Some(*name_span)),
        _ => Ok(None),
    }
}

fn identifier_span(
    ast: &SyntaxAst,
    mut expression: ExpressionId,
) -> Result<Option<Span>, AstError> {
    loop {
        let node = ast.expressions().get(expression)?;
        match node.payload() {
            Expression::Name => return Ok(Some(node.span())),
            Expression::Member { name_span, .. }
            | Expression::SuperMember { name_span, .. }
            | Expression::CallableReference { name_span, .. } => return Ok(Some(*name_span)),
            Expression::Group { expression: inner } => expression = *inner,
            _ => return Ok(None),
        }
    }
}

fn member_name_span(ast: &SyntaxAst, expression: ExpressionId) -> Result<Option<Span>, AstError> {
    let node = ast.expressions().get(expression)?;
    Ok(match node.payload() {
        Expression::Member { name_span, .. } => Some(*name_span),
        _ => None,
    })
}

fn merge_unit_targets(
    entries: &mut BTreeMap<(SourceUnitId, usize, usize), (Span, Vec<UnitDefinitionTarget>)>,
    source_unit: SourceUnitId,
    reference: Span,
    targets: impl IntoIterator<Item = UnitDefinitionTarget>,
) {
    entries
        .entry((source_unit, reference.start(), reference.end()))
        .or_insert_with(|| (reference, Vec::new()))
        .1
        .extend(targets);
}

fn replace_unit_targets(
    entries: &mut BTreeMap<(SourceUnitId, usize, usize), (Span, Vec<UnitDefinitionTarget>)>,
    source_unit: SourceUnitId,
    reference: Span,
    targets: impl IntoIterator<Item = UnitDefinitionTarget>,
) {
    entries.insert(
        (source_unit, reference.start(), reference.end()),
        (reference, targets.into_iter().collect()),
    );
}

#[derive(Debug)]
pub(crate) enum DefinitionIndexError {
    Ast(AstError),
    InvalidDeclaration(DeclarationId),
    InvalidSourceUnit(SourceUnitId),
    InvalidUnitSymbol(UnitSymbolId),
}

impl fmt::Display for DefinitionIndexError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ast(error) => write!(formatter, "definition index AST mismatch: {error}"),
            Self::InvalidDeclaration(declaration) => {
                write!(
                    formatter,
                    "definition index references unknown declaration {declaration:?}"
                )
            }
            Self::InvalidSourceUnit(source) => {
                write!(
                    formatter,
                    "definition index references unknown source unit {source:?}"
                )
            }
            Self::InvalidUnitSymbol(symbol) => {
                write!(
                    formatter,
                    "definition index references unknown unit symbol {symbol:?}"
                )
            }
        }
    }
}

impl Error for DefinitionIndexError {}

impl From<AstError> for DefinitionIndexError {
    fn from(error: AstError) -> Self {
        Self::Ast(error)
    }
}

#[cfg(test)]
mod tests;
