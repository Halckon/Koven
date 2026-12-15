//! SPEC-0392 §914–§915: `inlayHint/resolve` 与可安全应用的类型注解 `text_edits`。

use lang_frontend::{
    lexer::{Lexeme, LexemeKind, Symbol, TokenKind, lex},
    name_resolution::{CompilationUnitNames, Namespace, SourceUnitId, SymbolKind, UnitSymbolId},
    parser::ParsedFile,
    source::{SourceId, SourceMap},
    type_checking::{BuiltinType, CompilationUnitTypes, ParameterMode, UnitTypeId, UnitTypeKind},
};
use lsp_types::{
    InlayHint, InlayHintKind, InlayHintLabel, InlayHintLabelPart, InlayHintLabelPartTooltip,
    InlayHintTooltip, Location, MarkupContent, MarkupKind, Position, Range, TextEdit, Uri,
};

use crate::{
    ide_features::{doc_comments, extract_declaration_header, format_unit_type, position_in_range},
    position_adapter::{PositionMappingError, span_range},
    scope_query::visible_declarations,
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 收集指定文档可见范围内的局部绑定推断类型 Inlay Hints。
#[allow(clippy::too_many_arguments)]
pub(super) fn append_binding_type_inlay_hints(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    sources: &SourceMap,
    parsed_file: Option<&ParsedFile>,
    source_unit: SourceUnitId,
    source_id: SourceId,
    uri: &Uri,
    range: Range,
    hints: &mut Vec<InlayHint>,
) -> Result<(), PositionMappingError> {
    let Ok(source_text) = sources.source_text(source_id) else {
        return Ok(());
    };
    let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return Ok(());
    };

    let mut lexed_tokens: Option<Vec<Lexeme>> = None;
    for symbol in unit_names.resolution().symbols() {
        if symbol.is_synthetic()
            || !crate::ide_features_kernel::is_inlay_hint_symbol_kind(symbol.kind())
        {
            continue;
        }
        let span = symbol.span();
        if span.source_id() != source_id || span.is_empty() || span.end() > source_text.len() {
            continue;
        }
        let lsp_range = span_range(sources, span)?;
        let pos = lsp_range.end;
        if !position_in_range(pos, range) {
            continue;
        }
        let tokens = lexed_tokens.get_or_insert_with(|| {
            lex(sources, source_id)
                .map(|file| {
                    file.lexemes()
                        .iter()
                        .copied()
                        .filter(|l| !matches!(l.kind(), LexemeKind::Trivia(_)))
                        .collect()
                })
                .unwrap_or_default()
        });
        if has_explicit_type_annotation(tokens, span.end()) {
            continue;
        }
        let unit_symbol = UnitSymbolId::new(source_unit, symbol.id());
        let Some(ty_id) = typed.symbol_type(unit_symbol) else {
            continue;
        };
        if typed.types().get(ty_id) == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)) {
            continue;
        }
        let Some(ty_text) = format_unit_type(ty_id, typed, names) else {
            continue;
        };
        let text_edits = safe_inlay_hint_text_edits(
            symbol.kind(),
            ty_id,
            &ty_text,
            pos,
            typed,
            names,
            parsed_file,
            sources,
            source_unit,
        );
        hints.push(InlayHint {
            position: pos,
            label: InlayHintLabel::String(format!(": {ty_text}")),
            kind: Some(InlayHintKind::TYPE),
            text_edits,
            tooltip: None,
            padding_left: Some(false),
            padding_right: Some(false),
            data: Some(inlay_hint_data(uri, span.start())),
        });
    }
    Ok(())
}

fn has_explicit_type_annotation(non_trivia_tokens: &[Lexeme], after_name_offset: usize) -> bool {
    let idx = non_trivia_tokens.partition_point(|l| l.span().start() < after_name_offset);
    matches!(
        non_trivia_tokens.get(idx).map(|l| l.kind()),
        Some(LexemeKind::Token(TokenKind::Symbol(Symbol::Colon)))
    )
}

/// 构造 `inlayHint/resolve` 所需的紧凑 `data` 载荷。
pub(crate) fn inlay_hint_data(uri: &Uri, binding_offset: usize) -> serde_json::Value {
    serde_json::json!({
        "uri": uri.as_str(),
        "offset": binding_offset,
    })
}

/// 若推断类型可在当前作用域无损拼写且绑定语法允许显式 `: Type`，返回可双击应用的 `TextEdit`。
#[allow(clippy::too_many_arguments)]
pub(crate) fn safe_inlay_hint_text_edits(
    symbol_kind: SymbolKind,
    ty_id: UnitTypeId,
    ty_text: &str,
    position: Position,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_file: Option<&ParsedFile>,
    sources: &SourceMap,
    source_unit: SourceUnitId,
) -> Option<Vec<TextEdit>> {
    if !matches!(symbol_kind, SymbolKind::Variable | SymbolKind::Constant) {
        return None;
    }
    if ty_text.is_empty()
        || !is_type_spellable_in_scope(ty_id, typed, names, parsed_file, sources, source_unit, 0)
    {
        return None;
    }
    Some(vec![TextEdit::new(
        Range::new(position, position),
        format!(": {ty_text}"),
    )])
}

/// 响应 LSP 3.17 `inlayHint/resolve`：将字符串标签升级为带类型定义跳转链接的 `LabelParts` 并附加 `tooltip`。
pub(crate) fn resolve_inlay_hint(
    mut hint: InlayHint,
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    uri_for_source_unit: &dyn Fn(SourceUnitId) -> Option<Uri>,
) -> InlayHint {
    let Some(typed) = snapshot.typed() else {
        return hint;
    };
    let names = snapshot.name_snapshot().names();
    let sources = snapshot.name_snapshot().sources();
    let parsed_files = snapshot.name_snapshot().parsed_files();
    let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return hint;
    };

    let target_offset = hint
        .data
        .as_ref()
        .and_then(|d| d.get("offset"))
        .and_then(serde_json::Value::as_u64)
        .map(|v| v as usize);

    let symbol = if let Some(offset) = target_offset {
        unit_names
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.span().source_id() == source_id && s.span().start() == offset)
    } else {
        unit_names.resolution().symbols().iter().find(|s| {
            s.span().source_id() == source_id
                && span_range(sources, s.span())
                    .ok()
                    .is_some_and(|r| r.end == hint.position)
        })
    };

    let Some(symbol) = symbol else {
        return hint;
    };
    let unit_symbol = UnitSymbolId::new(source_unit, symbol.id());
    let Some(ty_id) = typed.symbol_type(unit_symbol) else {
        return hint;
    };

    let mut parts = vec![plain_part(": ")];
    if !push_type_label_parts(
        ty_id,
        typed,
        names,
        sources,
        parsed_files,
        uri_for_source_unit,
        0,
        &mut parts,
    ) {
        return hint;
    }

    hint.label = InlayHintLabel::LabelParts(parts);
    if let Some(tooltip_md) =
        build_type_tooltip_markdown(ty_id, typed, names, sources, parsed_files)
    {
        hint.tooltip = Some(InlayHintTooltip::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: tooltip_md,
        }));
    }
    hint
}

fn plain_part(value: impl Into<String>) -> InlayHintLabelPart {
    InlayHintLabelPart {
        value: value.into(),
        tooltip: None,
        location: None,
        command: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_type_label_parts(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    sources: &SourceMap,
    parsed_files: &[ParsedFile],
    uri_for_source_unit: &dyn Fn(SourceUnitId) -> Option<Uri>,
    depth: usize,
    out: &mut Vec<InlayHintLabelPart>,
) -> bool {
    if crate::ide_features_kernel::type_format_depth_exceeded(depth) {
        out.push(plain_part("..."));
        return true;
    }
    let Some(kind) = typed.types().get(ty) else {
        return false;
    };
    match kind {
        UnitTypeKind::Builtin(b) => {
            out.push(plain_part(format!("{b:?}")));
            true
        }
        UnitTypeKind::Nullable(inner) => {
            let is_fn = matches!(
                typed.types().get(*inner),
                Some(UnitTypeKind::Function { .. })
            );
            if is_fn {
                out.push(plain_part("("));
            }
            if !push_type_label_parts(
                *inner,
                typed,
                names,
                sources,
                parsed_files,
                uri_for_source_unit,
                depth + 1,
                out,
            ) {
                return false;
            }
            out.push(plain_part(if is_fn { ")?" } else { "?" }));
            true
        }
        UnitTypeKind::Function {
            move_only,
            parameters,
            return_type,
        } => {
            out.push(plain_part(if *move_only { "move (" } else { "(" }));
            for (idx, param) in parameters.iter().enumerate() {
                if idx > 0 {
                    out.push(plain_part(", "));
                }
                match param.mode() {
                    ParameterMode::Value => out.push(plain_part("own ")),
                    ParameterMode::Inout => out.push(plain_part("inout ")),
                    ParameterMode::Borrow => {}
                }
                if !push_type_label_parts(
                    param.ty(),
                    typed,
                    names,
                    sources,
                    parsed_files,
                    uri_for_source_unit,
                    depth + 1,
                    out,
                ) {
                    return false;
                }
            }
            out.push(plain_part(") -> "));
            push_type_label_parts(
                *return_type,
                typed,
                names,
                sources,
                parsed_files,
                uri_for_source_unit,
                depth + 1,
                out,
            )
        }
        UnitTypeKind::Nominal {
            declaration,
            arguments,
        } => {
            let decl = names
                .index()
                .declarations()
                .iter()
                .find(|d| d.id() == *declaration);
            let name = decl.map_or("?", |d| d.name()).to_owned();
            let location = decl.and_then(|d| {
                let uri = uri_for_source_unit(d.source_unit())?;
                let range = span_range(sources, d.name_span()).ok()?;
                Some(Location::new(uri, range))
            });
            let tooltip = decl
                .and_then(|d| describe_nominal_decl_markdown(d, names, sources, parsed_files))
                .map(|value| {
                    InlayHintLabelPartTooltip::MarkupContent(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value,
                    })
                });
            out.push(InlayHintLabelPart {
                value: name,
                tooltip,
                location,
                command: None,
            });
            if !arguments.is_empty() {
                out.push(plain_part("<"));
                for (idx, arg) in arguments.iter().enumerate() {
                    if idx > 0 {
                        out.push(plain_part(", "));
                    }
                    if !push_type_label_parts(
                        *arg,
                        typed,
                        names,
                        sources,
                        parsed_files,
                        uri_for_source_unit,
                        depth + 1,
                        out,
                    ) {
                        return false;
                    }
                }
                out.push(plain_part(">"));
            }
            true
        }
        UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        } => {
            out.push(plain_part(format!("{constructor:?}")));
            if !arguments.is_empty() {
                out.push(plain_part("<"));
                for (idx, arg) in arguments.iter().enumerate() {
                    if idx > 0 {
                        out.push(plain_part(", "));
                    }
                    if !push_type_label_parts(
                        *arg,
                        typed,
                        names,
                        sources,
                        parsed_files,
                        uri_for_source_unit,
                        depth + 1,
                        out,
                    ) {
                        return false;
                    }
                }
                out.push(plain_part(">"));
            }
            true
        }
        UnitTypeKind::EnumCase { root, .. } => push_type_label_parts(
            *root,
            typed,
            names,
            sources,
            parsed_files,
            uri_for_source_unit,
            depth + 1,
            out,
        ),
        UnitTypeKind::TypeParameter(sym) => {
            let name = names
                .source_units()
                .iter()
                .find(|u| u.source_unit() == sym.source_unit())
                .and_then(|u| {
                    u.resolution()
                        .symbols()
                        .iter()
                        .find(|s| s.id() == sym.symbol())
                })
                .map_or("T", |s| s.name());
            out.push(plain_part(name));
            true
        }
        UnitTypeKind::StaticSelf(_) => {
            out.push(plain_part("Self"));
            true
        }
        UnitTypeKind::Capability(cap) => {
            out.push(plain_part(format!("{cap:?}")));
            true
        }
        UnitTypeKind::IntegerLiteral(_) | UnitTypeKind::Deferred(_) | UnitTypeKind::Error => false,
    }
}

fn build_type_tooltip_markdown(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    sources: &SourceMap,
    parsed_files: &[ParsedFile],
) -> Option<String> {
    if let Some(decl_id) = root_nominal_declaration(ty, typed)
        && let Some(decl) = names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == decl_id)
        && let Some(md) = describe_nominal_decl_markdown(decl, names, sources, parsed_files)
    {
        return Some(md);
    }
    let formatted = format_unit_type(ty, typed, names)?;
    Some(format!("```koven\n{formatted}\n```"))
}

fn root_nominal_declaration(
    mut ty: UnitTypeId,
    typed: &CompilationUnitTypes,
) -> Option<lang_frontend::name_resolution::DeclarationId> {
    for _ in 0..8 {
        match typed.types().get(ty)? {
            UnitTypeKind::Nominal { declaration, .. } => return Some(*declaration),
            UnitTypeKind::Nullable(inner)
            | UnitTypeKind::EnumCase { root: inner, .. }
            | UnitTypeKind::StaticSelf(inner) => ty = *inner,
            _ => return None,
        }
    }
    None
}

fn describe_nominal_decl_markdown(
    decl: &lang_frontend::name_resolution::UnitDeclaration,
    names: &CompilationUnitNames,
    sources: &SourceMap,
    parsed_files: &[ParsedFile],
) -> Option<String> {
    let text = sources.source_text(decl.name_span().source_id()).ok()?;
    let ast_span = parsed_files
        .iter()
        .find(|p| p.source_id() == decl.name_span().source_id())
        .and_then(|p| p.ast().items().get(decl.root()).ok())
        .map(|item| item.span());
    let header = extract_declaration_header(text, ast_span, decl.name_span().start());
    let sig = if header.is_empty() {
        decl.name().to_owned()
    } else {
        header
    };
    let pkg = names
        .index()
        .packages()
        .get(decl.package().index())
        .and_then(|p| p.name())
        .filter(|n| !n.is_default())
        .map(|n| format!("`package {}`", n.segments().join(".")));
    let doc = doc_comments::doc_for_declaration(sources, parsed_files, decl);

    let mut md = String::new();
    if let Some(pkg_line) = pkg {
        md.push_str(&pkg_line);
        md.push_str("\n\n");
    }
    md.push_str("```koven\n");
    md.push_str(&sig);
    md.push_str("\n```");
    if let Some(doc_text) = doc {
        md.push_str("\n\n---\n\n");
        md.push_str(&doc_text);
    }
    Some(md)
}

fn is_type_spellable_in_scope(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed_file: Option<&ParsedFile>,
    sources: &SourceMap,
    source_unit: SourceUnitId,
    depth: usize,
) -> bool {
    if crate::ide_features_kernel::type_format_depth_exceeded(depth) {
        return false;
    }
    let Some(kind) = typed.types().get(ty) else {
        return false;
    };
    match kind {
        UnitTypeKind::Builtin(_) | UnitTypeKind::TypeParameter(_) => true,
        UnitTypeKind::Nullable(inner) => is_type_spellable_in_scope(
            *inner,
            typed,
            names,
            parsed_file,
            sources,
            source_unit,
            depth + 1,
        ),
        UnitTypeKind::Function {
            parameters,
            return_type,
            ..
        } => {
            parameters.iter().all(|p| {
                is_type_spellable_in_scope(
                    p.ty(),
                    typed,
                    names,
                    parsed_file,
                    sources,
                    source_unit,
                    depth + 1,
                )
            }) && is_type_spellable_in_scope(
                *return_type,
                typed,
                names,
                parsed_file,
                sources,
                source_unit,
                depth + 1,
            )
        }
        UnitTypeKind::Intrinsic { arguments, .. } => arguments.iter().all(|&arg| {
            is_type_spellable_in_scope(
                arg,
                typed,
                names,
                parsed_file,
                sources,
                source_unit,
                depth + 1,
            )
        }),
        UnitTypeKind::Nominal {
            declaration,
            arguments,
        } => {
            let Some(decl) = names
                .index()
                .declarations()
                .iter()
                .find(|d| d.id() == *declaration)
            else {
                return false;
            };
            let visible = visible_declarations(names, parsed_file, sources, source_unit);
            let bare_visible = visible.iter().any(|(visible_name, d)| {
                d.namespace() == Namespace::Type
                    && d.id() == *declaration
                    && visible_name == decl.name()
            });
            bare_visible
                && arguments.iter().all(|&arg| {
                    is_type_spellable_in_scope(
                        arg,
                        typed,
                        names,
                        parsed_file,
                        sources,
                        source_unit,
                        depth + 1,
                    )
                })
        }
        UnitTypeKind::EnumCase { root, .. } => is_type_spellable_in_scope(
            *root,
            typed,
            names,
            parsed_file,
            sources,
            source_unit,
            depth + 1,
        ),
        UnitTypeKind::StaticSelf(_)
        | UnitTypeKind::Capability(_)
        | UnitTypeKind::IntegerLiteral(_)
        | UnitTypeKind::Deferred(_)
        | UnitTypeKind::Error => false,
    }
}
