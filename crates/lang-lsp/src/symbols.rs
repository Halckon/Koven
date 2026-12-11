//! `textDocument/documentSymbol` 与 `workspace/symbol` 实现（支持 AST 回退与 Flat/Nested 能力协商）。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::{SourceUnitId, SymbolKind as FrontSymbolKind, UnitDeclaration, UnitSymbolId},
    parser::{ClassifierKind, Item, NameMarker, ParsedFile},
    source::{SourceId, SourceMap, Span},
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, CompilationUnitTypes, NominalKind, ParameterMode,
        UnitCallableSignature, UnitFieldSignature, UnitTypeId,
    },
};
use lsp_types::{DocumentSymbol, Location, SymbolInformation, SymbolKind, Uri};

use crate::{
    ide_features::{format_unit_type, format_unit_type_with_substitutions},
    position_adapter::{PositionMappingError, span_range},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 去重同一 `object` 在 Type/Value 双命名空间产生的重复声明，优先保留 `Namespace::Type` 以保留成员树。
fn deduplicated_declarations(declarations: &[UnitDeclaration]) -> Vec<&UnitDeclaration> {
    let mut by_span: BTreeMap<(SourceUnitId, usize, usize), &UnitDeclaration> = BTreeMap::new();
    for decl in declarations {
        let key = (
            decl.source_unit(),
            decl.name_span().start(),
            decl.name_span().end(),
        );
        if crate::symbols_kernel::should_replace_declaration(
            by_span.get(&key).map(|existing| existing.namespace()),
        ) {
            by_span.insert(key, decl);
        }
    }
    by_span.into_values().collect()
}

/// 将层级 `DocumentSymbol` 树展平为 `SymbolInformation`（供不支持 `hierarchicalDocumentSymbolSupport` 的客户端使用）。
pub(crate) fn flatten_document_symbols(
    uri: &Uri,
    symbols: &[DocumentSymbol],
) -> Vec<SymbolInformation> {
    let mut out = Vec::new();
    for sym in symbols {
        push_flattened(uri, sym, None, &mut out);
    }
    out
}

fn push_flattened(
    uri: &Uri,
    sym: &DocumentSymbol,
    container_name: Option<String>,
    out: &mut Vec<SymbolInformation>,
) {
    #[allow(deprecated)]
    out.push(SymbolInformation {
        name: sym.name.clone(),
        kind: sym.kind,
        tags: sym.tags.clone(),
        deprecated: sym.deprecated,
        location: Location::new(uri.clone(), sym.selection_range),
        container_name,
    });
    if let Some(children) = &sym.children {
        for child in children {
            push_flattened(uri, child, Some(sym.name.clone()), out);
        }
    }
}

/// 为单个源码文件构造确定性的层级 `DocumentSymbol` 树（当全单元类型检查失败时自动回退到 AST 提取成员与枚举变体）。
pub(crate) fn document_symbols(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
) -> Result<Vec<DocumentSymbol>, PositionMappingError> {
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let typed = snapshot.typed();
    let parsed_file = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id);

    let mut out = Vec::new();
    for decl in deduplicated_declarations(names.index().declarations()) {
        if decl.source_unit() != source_unit {
            continue;
        }
        let selection_range = span_range(sources, decl.name_span())?;
        let full_span = parsed_file
            .and_then(|p| p.ast().items().get(decl.root()).ok())
            .map_or(decl.name_span(), |item| item.span());
        let range = span_range(sources, full_span)?;

        let mut children = Vec::new();
        let mut detail = None;
        if let Some(typed) = typed
            && let Some(sig) = typed.signatures().declaration(decl.id())
        {
            if let Some(callable) = sig.callable() {
                detail = Some(format_callable_detail(callable, typed, names));
            } else if let Some(nominal) = sig.nominal() {
                let ast_members = parsed_file
                    .map(|p| ast_classifier_members(sources, p, decl.root()))
                    .unwrap_or_default();
                let ast_full_span = |sel: Span| -> Span {
                    ast_members
                        .iter()
                        .find_map(|(_, _, full, s)| (*s == sel).then_some(*full))
                        .unwrap_or(sel)
                };
                for field in nominal.fields() {
                    if field.span().source_id() == source_id {
                        let full = ast_full_span(field.span());
                        children.push(field_symbol(sources, field, full, typed, names)?);
                    }
                }
                for case in nominal.enum_cases() {
                    if case.name_span().source_id() == source_id {
                        let sel = span_range(sources, case.name_span())?;
                        let full = span_range(sources, ast_full_span(case.name_span()))?;
                        #[allow(deprecated)]
                        children.push(DocumentSymbol {
                            name: case.name().to_owned(),
                            detail: Some(format_enum_case_detail(
                                case,
                                sig.ty(),
                                decl.name(),
                                typed,
                                names,
                            )),
                            kind: SymbolKind::ENUM_MEMBER,
                            tags: None,
                            deprecated: None,
                            range: full,
                            selection_range: sel,
                            children: None,
                        });
                    }
                }
                for member in nominal
                    .members()
                    .iter()
                    .chain(nominal.companion_members().iter())
                {
                    if member.name_span().source_id() == source_id {
                        let sel = span_range(sources, member.name_span())?;
                        let full_span = parsed_file
                            .and_then(|p| find_member_item_span(p, member.name_span()))
                            .unwrap_or_else(|| member.name_span());
                        let full = span_range(sources, full_span)?;
                        #[allow(deprecated)]
                        children.push(DocumentSymbol {
                            name: member.name().to_owned(),
                            detail: Some(format_callable_detail(member, typed, names)),
                            kind: SymbolKind::METHOD,
                            tags: None,
                            deprecated: None,
                            range: full,
                            selection_range: sel,
                            children: None,
                        });
                    }
                }
                if parsed_file.is_some() {
                    let unit_names = names
                        .source_units()
                        .iter()
                        .find(|u| u.source_unit() == source_unit);
                    for (name, kind, full, sel) in ast_members {
                        if kind == AstMemberKind::Constant {
                            let r = span_range(sources, full)?;
                            let sr = span_range(sources, sel)?;
                            let const_detail = unit_names
                                .and_then(|u| {
                                    u.resolution().symbols().iter().find(|s| s.span() == sel)
                                })
                                .and_then(|sym| {
                                    typed.symbol_type(UnitSymbolId::new(source_unit, sym.id()))
                                })
                                .and_then(|ty| format_unit_type(ty, typed, names));
                            #[allow(deprecated)]
                            children.push(DocumentSymbol {
                                name,
                                detail: const_detail,
                                kind: kind.symbol_kind(),
                                tags: None,
                                deprecated: None,
                                range: r,
                                selection_range: sr,
                                children: None,
                            });
                        } else if kind == AstMemberKind::Deinit {
                            let r = span_range(sources, full)?;
                            let sr = span_range(sources, sel)?;
                            #[allow(deprecated)]
                            children.push(DocumentSymbol {
                                name,
                                detail: Some("() -> Unit".to_owned()),
                                kind: kind.symbol_kind(),
                                tags: None,
                                deprecated: None,
                                range: r,
                                selection_range: sr,
                                children: None,
                            });
                        }
                    }
                }
            } else if let Some(ty_text) = typed
                .symbol_type(sig.symbol())
                .and_then(|ty| format_unit_type(ty, typed, names))
                .or_else(|| format_unit_type(sig.ty(), typed, names))
            {
                detail = Some(ty_text);
            }
        } else if let Some(parsed) = parsed_file {
            // AST fallback: keep fields, enum variants, and methods visible even when another file fails type-checking.
            for (name, kind, full, sel) in ast_classifier_members(sources, parsed, decl.root()) {
                let r = span_range(sources, full)?;
                let sr = span_range(sources, sel)?;
                #[allow(deprecated)]
                children.push(DocumentSymbol {
                    name,
                    detail: None,
                    kind: kind.symbol_kind(),
                    tags: None,
                    deprecated: None,
                    range: r,
                    selection_range: sr,
                    children: None,
                });
            }
        }

        children.sort_by(|a, b| {
            (
                a.selection_range.start.line,
                a.selection_range.start.character,
                &a.name,
            )
                .cmp(&(
                    b.selection_range.start.line,
                    b.selection_range.start.character,
                    &b.name,
                ))
        });

        #[allow(deprecated)]
        out.push(DocumentSymbol {
            name: decl.name().to_owned(),
            detail,
            kind: decl_symbol_kind(decl, typed, parsed_file),
            tags: None,
            deprecated: None,
            range,
            selection_range,
            children: (!children.is_empty()).then_some(children),
        });
    }

    out.sort_by(|a, b| {
        (
            a.selection_range.start.line,
            a.selection_range.start.character,
            &a.name,
        )
            .cmp(&(
                b.selection_range.start.line,
                b.selection_range.start.character,
                &b.name,
            ))
    });
    Ok(out)
}

/// 在整个编译单元内按大小写不敏感子串搜索符号（支持 `workspace/symbol` 及无 typed 快照时的 AST 回退）。
pub(crate) fn workspace_symbols(
    snapshot: &UnitAnalysisSnapshot,
    uris_by_source_unit: &BTreeMap<SourceUnitId, Uri>,
    query: &str,
) -> Result<Vec<SymbolInformation>, PositionMappingError> {
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let typed = snapshot.typed();
    let parsed_files = snapshot.name_snapshot().parsed_files();
    let needle = query.to_ascii_lowercase();

    let mut out = Vec::new();
    for decl in deduplicated_declarations(names.index().declarations()) {
        let Some(uri) = uris_by_source_unit.get(&decl.source_unit()) else {
            continue;
        };
        let pkg_name = names
            .index()
            .packages()
            .get(decl.package().index())
            .and_then(|pkg| pkg.name())
            .filter(|name| !name.is_default())
            .map(|name| name.segments().join("."));

        let parsed = parsed_files
            .iter()
            .find(|p| p.source_id() == decl.name_span().source_id());

        if matches_query(decl.name(), &needle) {
            let range = span_range(sources, decl.name_span())?;
            #[allow(deprecated)]
            out.push(SymbolInformation {
                name: decl.name().to_owned(),
                kind: decl_symbol_kind(decl, typed, parsed),
                tags: None,
                deprecated: None,
                location: Location::new(uri.clone(), range),
                container_name: pkg_name.clone(),
            });
        }

        let container = Some(match &pkg_name {
            Some(pkg) => format!("{pkg}.{}", decl.name()),
            None => decl.name().to_owned(),
        });

        if let Some(typed) = typed
            && let Some(sig) = typed.signatures().declaration(decl.id())
            && let Some(nominal) = sig.nominal()
        {
            for member in nominal
                .members()
                .iter()
                .chain(nominal.companion_members().iter())
            {
                if matches_query(member.name(), &needle) {
                    let range = span_range(sources, member.name_span())?;
                    #[allow(deprecated)]
                    out.push(SymbolInformation {
                        name: member.name().to_owned(),
                        kind: SymbolKind::METHOD,
                        tags: None,
                        deprecated: None,
                        location: Location::new(uri.clone(), range),
                        container_name: container.clone(),
                    });
                }
            }
            for case in nominal.enum_cases() {
                if matches_query(case.name(), &needle) {
                    let range = span_range(sources, case.name_span())?;
                    #[allow(deprecated)]
                    out.push(SymbolInformation {
                        name: case.name().to_owned(),
                        kind: SymbolKind::ENUM_MEMBER,
                        tags: None,
                        deprecated: None,
                        location: Location::new(uri.clone(), range),
                        container_name: container.clone(),
                    });
                }
            }
            if let Some(parsed) = parsed {
                for (name, kind, _, sel) in ast_classifier_members(sources, parsed, decl.root()) {
                    if matches!(kind, AstMemberKind::Constant | AstMemberKind::Deinit)
                        && matches_query(&name, &needle)
                    {
                        let range = span_range(sources, sel)?;
                        #[allow(deprecated)]
                        out.push(SymbolInformation {
                            name,
                            kind: kind.symbol_kind(),
                            tags: None,
                            deprecated: None,
                            location: Location::new(uri.clone(), range),
                            container_name: container.clone(),
                        });
                    }
                }
            }
        } else if let Some(parsed) = parsed {
            for (name, kind, _, sel) in ast_classifier_members(sources, parsed, decl.root()) {
                let symbol_kind = kind.symbol_kind();
                if crate::symbols_kernel::is_workspace_fallback_member_kind(symbol_kind)
                    && matches_query(&name, &needle)
                {
                    let range = span_range(sources, sel)?;
                    #[allow(deprecated)]
                    out.push(SymbolInformation {
                        name,
                        kind: symbol_kind,
                        tags: None,
                        deprecated: None,
                        location: Location::new(uri.clone(), range),
                        container_name: container.clone(),
                    });
                }
            }
        }
    }

    out.sort_by(|a, b| {
        (
            a.name.as_str(),
            a.location.uri.as_str(),
            a.location.range.start.line,
            a.location.range.start.character,
        )
            .cmp(&(
                b.name.as_str(),
                b.location.uri.as_str(),
                b.location.range.start.line,
                b.location.range.start.character,
            ))
    });
    Ok(out)
}

/// 根据成员函数名 `Span` 在 AST 中反查完整成员声明（含修饰符与方法体）的 `Span`。
fn find_member_item_span(parsed: &ParsedFile, name_span: Span) -> Option<Span> {
    let mut best: Option<Span> = None;
    for (_, node) in parsed.ast().items().iter() {
        let matches = match node.payload() {
            Item::Function {
                name: NameMarker::Present(s),
                ..
            } => *s == name_span,
            Item::Modified { declaration, .. } => parsed
                .ast()
                .items()
                .get(*declaration)
                .ok()
                .is_some_and(|inner| {
                    matches!(
                        inner.payload(),
                        Item::Function { name: NameMarker::Present(s), .. } if *s == name_span
                    )
                }),
            _ => false,
        };
        if matches {
            let span = node.span();
            // Prefer the outer `Item::Modified` span when present (strictly larger span).
            if crate::symbols_kernel::should_replace_member_span(best.map(|b| b.len()), span.len())
            {
                best = Some(span);
            }
        }
    }
    best
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AstMemberKind {
    Field,
    EnumMember,
    Method,
    Constant,
    Deinit,
}

impl AstMemberKind {
    const fn symbol_kind(self) -> SymbolKind {
        match self {
            Self::Field => SymbolKind::FIELD,
            Self::EnumMember => SymbolKind::ENUM_MEMBER,
            Self::Method | Self::Deinit => SymbolKind::METHOD,
            Self::Constant => SymbolKind::CONSTANT,
        }
    }
}

fn ast_classifier_members(
    sources: &SourceMap,
    parsed: &ParsedFile,
    root: lang_frontend::ast::ItemId,
) -> Vec<(String, AstMemberKind, Span, Span)> {
    let Ok(text) = sources.source_text(parsed.source_id()) else {
        return Vec::new();
    };
    let Ok(root_node) = parsed.ast().items().get(root) else {
        return Vec::new();
    };
    let classifier_payload = match root_node.payload() {
        Item::Modified { declaration, .. } => parsed
            .ast()
            .items()
            .get(*declaration)
            .ok()
            .map(|n| n.payload()),
        other => Some(other),
    };
    let Some(Item::Classifier(classifier)) = classifier_payload else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(ctor) = &classifier.primary_constructor {
        for field in &ctor.fields {
            if let NameMarker::Present(s) = field.name
                && s.end() <= text.len()
            {
                out.push((
                    text[s.start()..s.end()].to_owned(),
                    AstMemberKind::Field,
                    field.span,
                    s,
                ));
            }
        }
    }
    if let Some(body) = &classifier.body {
        for variant in &body.variants {
            if let NameMarker::Present(s) = variant.name
                && s.end() <= text.len()
            {
                out.push((
                    text[s.start()..s.end()].to_owned(),
                    AstMemberKind::EnumMember,
                    variant.span,
                    s,
                ));
            }
        }
        for &member_id in &body.members {
            collect_ast_member_item(parsed, text, member_id, &mut out);
        }
    }
    out
}

fn collect_ast_member_item(
    parsed: &ParsedFile,
    text: &str,
    item_id: lang_frontend::ast::ItemId,
    out: &mut Vec<(String, AstMemberKind, Span, Span)>,
) {
    let Ok(node) = parsed.ast().items().get(item_id) else {
        return;
    };
    let full = node.span();
    let payload = match node.payload() {
        Item::Modified { declaration, .. } => parsed
            .ast()
            .items()
            .get(*declaration)
            .ok()
            .map(|n| n.payload()),
        other => Some(other),
    };
    match payload {
        Some(Item::Function {
            name: NameMarker::Present(s),
            ..
        }) if s.end() <= text.len() => {
            out.push((
                text[s.start()..s.end()].to_owned(),
                AstMemberKind::Method,
                full,
                *s,
            ));
        }
        Some(Item::Constant {
            name: NameMarker::Present(s),
            ..
        }) if s.end() <= text.len() => {
            out.push((
                text[s.start()..s.end()].to_owned(),
                AstMemberKind::Constant,
                full,
                *s,
            ));
        }
        Some(Item::Deinit { deinit_span, .. }) if deinit_span.end() <= text.len() => {
            out.push((
                "deinit".to_owned(),
                AstMemberKind::Deinit,
                full,
                *deinit_span,
            ));
        }
        Some(Item::Companion(comp)) => {
            for &comp_item in &comp.body.members {
                collect_ast_member_item(parsed, text, comp_item, out);
            }
        }
        _ => {}
    }
}

fn matches_query(name: &str, needle_lower: &str) -> bool {
    needle_lower.is_empty() || name.to_ascii_lowercase().contains(needle_lower)
}

fn field_symbol(
    sources: &SourceMap,
    field: &UnitFieldSignature,
    full_span: Span,
    typed: &CompilationUnitTypes,
    names: &lang_frontend::name_resolution::CompilationUnitNames,
) -> Result<DocumentSymbol, PositionMappingError> {
    let range = span_range(sources, full_span)?;
    let selection_range = span_range(sources, field.span())?;
    let detail = format_unit_type(field.ty(), typed, names);
    #[allow(deprecated)]
    Ok(DocumentSymbol {
        name: field.name().to_owned(),
        detail,
        kind: SymbolKind::FIELD,
        tags: None,
        deprecated: None,
        range,
        selection_range,
        children: None,
    })
}

pub(crate) fn format_callable_detail(
    callable: &UnitCallableSignature,
    typed: &CompilationUnitTypes,
    names: &lang_frontend::name_resolution::CompilationUnitNames,
) -> String {
    format_callable_detail_with_substitutions(callable, typed, names, &[])
}

pub(crate) fn format_callable_detail_with_substitutions(
    callable: &UnitCallableSignature,
    typed: &CompilationUnitTypes,
    names: &lang_frontend::name_resolution::CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
) -> String {
    let params = callable
        .parameters()
        .iter()
        .map(|param| {
            let name = param.name().unwrap_or("_");
            let ty = format_unit_type_with_substitutions(param.ty(), typed, names, substitutions)
                .unwrap_or_else(|| "?".to_owned());
            let mode = match param.mode() {
                ParameterMode::Value => "own ",
                ParameterMode::Borrow => "",
                ParameterMode::Inout => "inout ",
            };
            format!("{mode}{name}: {ty}")
        })
        .collect::<Vec<_>>()
        .join(", ");
    let ret =
        format_unit_type_with_substitutions(callable.return_type(), typed, names, substitutions)
            .unwrap_or_else(|| "Unit".to_owned());
    let ret_clause = match callable.result_source() {
        CallableResultSource::Borrow(contract) => {
            let origin = match contract.origin() {
                BorrowReturnOrigin::Receiver => "this",
                BorrowReturnOrigin::Parameter(i) => callable
                    .parameters()
                    .get(i)
                    .and_then(|p| p.name())
                    .unwrap_or("_"),
            };
            format!("borrow {ret} from {origin}")
        }
        CallableResultSource::Carrier(contract) if contract.from_span().is_some() => {
            let origin = match contract.origin() {
                BorrowReturnOrigin::Receiver => "this",
                BorrowReturnOrigin::Parameter(i) => callable
                    .parameters()
                    .get(i)
                    .and_then(|p| p.name())
                    .unwrap_or("_"),
            };
            format!("{ret} from {origin}")
        }
        _ => ret,
    };
    format!("({params}) -> {ret_clause}")
}

fn decl_symbol_kind(
    decl: &UnitDeclaration,
    typed: Option<&CompilationUnitTypes>,
    parsed_file: Option<&ParsedFile>,
) -> SymbolKind {
    if decl.kind() == FrontSymbolKind::Classifier {
        if let Some(nominal) = typed
            .and_then(|t| t.signatures().declaration(decl.id()))
            .and_then(|s| s.nominal())
        {
            return match nominal.kind() {
                NominalKind::Interface => SymbolKind::INTERFACE,
                NominalKind::EnumClass => SymbolKind::ENUM,
                NominalKind::Object => SymbolKind::OBJECT,
                NominalKind::Class | NominalKind::ValueClass => SymbolKind::CLASS,
            };
        }
        if let Some(parsed) = parsed_file
            && let Ok(node) = parsed.ast().items().get(decl.root())
        {
            let payload = match node.payload() {
                Item::Modified { declaration, .. } => parsed
                    .ast()
                    .items()
                    .get(*declaration)
                    .ok()
                    .map(|n| n.payload()),
                other => Some(other),
            };
            if let Some(Item::Classifier(c)) = payload {
                return match c.kind {
                    ClassifierKind::Interface { .. } => SymbolKind::INTERFACE,
                    ClassifierKind::EnumClass { .. } => SymbolKind::ENUM,
                    ClassifierKind::Object { .. } => SymbolKind::OBJECT,
                    _ => SymbolKind::CLASS,
                };
            }
        }
    }
    map_symbol_kind(decl.kind())
}

pub(crate) fn format_enum_case_detail(
    case: &lang_frontend::type_checking::UnitEnumCaseSignature,
    owner_ty: UnitTypeId,
    enum_name: &str,
    typed: &CompilationUnitTypes,
    names: &lang_frontend::name_resolution::CompilationUnitNames,
) -> String {
    let owner = format_unit_type(owner_ty, typed, names).unwrap_or_else(|| enum_name.to_owned());
    if case.payloads().is_empty() {
        return owner;
    }
    let params = case
        .payloads()
        .iter()
        .map(|f| {
            let ty = format_unit_type(f.ty(), typed, names).unwrap_or_else(|| "?".to_owned());
            format!("{}: {ty}", f.name())
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("({params}) -> {owner}")
}

fn map_symbol_kind(kind: FrontSymbolKind) -> SymbolKind {
    crate::symbols_kernel::map_symbol_kind(kind)
}
