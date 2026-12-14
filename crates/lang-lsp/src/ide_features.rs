//! LSP IDE 语义查询：Hover、Inlay Hints 与 Rename 校验/准备。

mod chaining_hints;
mod construct_hover;
pub(crate) mod doc_comments;
pub(crate) mod inlay_hint_resolve;
mod keyword_literal_hover;
mod member_hover;
mod override_hover;

use std::collections::BTreeMap;

use lang_frontend::{
    lexer::{Keyword, Lexeme, LexemeKind, Symbol, TokenKind, lex},
    name_resolution::{CompilationUnitNames, SourceUnitId, SymbolKind, UnitSymbolId},
    parser::{Item, NameMarker, ParsedFile, VariableKind},
    source::{SourceId, SourceMap, Span},
    type_checking::{
        BuiltinType, CompilationUnitTypes, ParameterMode, UnitNominalSignature, UnitTypeId,
        UnitTypeKind, UnitTypeParameterBound,
    },
};
use lsp_types::{
    Hover, HoverContents, InlayHint, InlayHintKind, InlayHintLabel, MarkupContent, MarkupKind,
    Position, PrepareRenameResponse, Range,
};

use crate::{
    position_adapter::{PositionMappingError, span_range},
    rename::{RenameError, is_valid_rename_identifier, span_slice},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 在给定位置计算 `textDocument/hover`。
pub(crate) fn hover_at(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    offset: usize,
) -> Result<Option<Hover>, PositionMappingError> {
    let fallback = || match member_hover::intrinsic_member_hover_at(snapshot, source_unit, offset)?
    {
        Some(h) => Ok(Some(h)),
        None => keyword_literal_hover::keyword_or_literal_hover_at(snapshot, source_unit, offset),
    };
    let Some((ref_span, targets)) = snapshot.definitions().entry_at(source_unit, offset) else {
        return fallback();
    };
    if targets.is_empty() {
        return fallback();
    }
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let typed = snapshot.typed();
    let parsed_files = snapshot.name_snapshot().parsed_files();

    let mut signatures = Vec::new();
    let mut docs = Vec::new();
    let mut pkg_line: Option<String> = None;

    for &target in targets {
        let Some(target_source) = names
            .index()
            .source_units()
            .iter()
            .find(|u| u.id() == target.source_unit)
        else {
            continue;
        };
        let target_source_id = target_source.source_id();
        let Ok(target_text) = sources.source_text(target_source_id) else {
            continue;
        };
        let (ref_expr_type, ref_receiver_type, ref_call_type_args) = if source_unit
            != target.source_unit
            || ref_span != target.span
        {
            member_hover::hover_ref_type_context(names, typed, parsed_files, source_unit, ref_span)
        } else {
            (None, None, None)
        };
        let (signature, doc_comment) = describe_target(
            sources,
            names,
            typed,
            parsed_files,
            target.source_unit,
            target.span,
            target_text,
            ref_expr_type,
            ref_receiver_type,
            ref_call_type_args,
        );
        if let Some(sig) = signature {
            if !signatures.contains(&sig) {
                signatures.push(sig);
            }
            if pkg_line.is_none() {
                pkg_line = names
                    .index()
                    .packages()
                    .get(target_source.package().index())
                    .and_then(|pkg| pkg.name())
                    .filter(|name| !name.is_default())
                    .map(|name| format!("`package {}`", name.segments().join(".")));
            }
            if let Some(doc) = doc_comment
                && !docs.contains(&doc)
            {
                docs.push(doc);
            }
        }
    }

    if signatures.is_empty() {
        return Ok(None);
    }

    let mut markdown = String::new();
    if let Some(pkg) = pkg_line {
        markdown.push_str(&pkg);
        markdown.push_str("\n\n");
    }
    markdown.push_str("```koven\n");
    markdown.push_str(&signatures.join("\n"));
    markdown.push_str("\n```");
    if !docs.is_empty() {
        markdown.push_str("\n\n---\n\n");
        markdown.push_str(&docs.join("\n\n"));
    }

    let range = span_range(sources, ref_span)?;
    Ok(Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: markdown,
        }),
        range: Some(range),
    }))
}

/// 为指定文档的可见范围生成局部绑定推断类型 Inlay Hints。
pub(crate) fn inlay_hints_for_source(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    uri: &lsp_types::Uri,
    range: Range,
) -> Result<Vec<InlayHint>, PositionMappingError> {
    let Some(typed) = snapshot.typed() else {
        return Ok(Vec::new());
    };
    let sources = snapshot.name_snapshot().sources();
    let names = snapshot.name_snapshot().names();
    let parsed_file = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id);
    let Ok(source_text) = sources.source_text(source_id) else {
        return Ok(Vec::new());
    };
    let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == source_unit)
    else {
        return Ok(Vec::new());
    };

    let mut lexed_tokens: Option<Vec<Lexeme>> = None;
    let mut hints = Vec::new();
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
        let text_edits = inlay_hint_resolve::safe_inlay_hint_text_edits(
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
            data: Some(inlay_hint_resolve::inlay_hint_data(uri, span.start())),
        });
    }
    if let Some(parsed) = parsed_file {
        chaining_hints::add_chaining_hints(
            typed,
            names,
            parsed,
            sources,
            source_unit,
            range,
            &mut hints,
        )?;
    }
    hints.sort_by_key(|h| (h.position.line, h.position.character));
    Ok(hints)
}

/// 检查光标处符号是否支持安全重命名，并返回范围与占位名称；不可安全重命名时返回可读错误原因。
pub(crate) fn prepare_rename_at(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    offset: usize,
) -> Result<Option<PrepareRenameResponse>, RenameError> {
    if snapshot.typed().is_none() {
        return Err(RenameError::IncompleteAnalysis);
    }
    let sources = snapshot.name_snapshot().sources();
    let Some((ref_span, _)) = snapshot.definitions().entry_at(source_unit, offset) else {
        return Ok(None);
    };
    if snapshot
        .definitions()
        .plan_rename_at(source_unit, offset, sources)?
        .is_none()
    {
        return Ok(None);
    }
    let Some(placeholder) = span_slice(sources, ref_span) else {
        return Ok(None);
    };
    if !is_valid_rename_identifier(placeholder) {
        return Ok(None);
    }
    let range = span_range(sources, ref_span)?;
    Ok(Some(PrepareRenameResponse::RangeWithPlaceholder {
        range,
        placeholder: placeholder.to_owned(),
    }))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn describe_target(
    sources: &SourceMap,
    names: &CompilationUnitNames,
    typed: Option<&CompilationUnitTypes>,
    parsed_files: &[ParsedFile],
    target_unit: SourceUnitId,
    target_span: Span,
    target_text: &str,
    ref_expr_type: Option<UnitTypeId>,
    ref_receiver_type: Option<UnitTypeId>,
    ref_call_type_args: Option<&[UnitTypeId]>,
) -> (Option<String>, Option<String>) {
    // 1. Top-level or member declaration
    if let Some(decl) = names
        .index()
        .declarations()
        .iter()
        .find(|d| d.source_unit() == target_unit && d.name_span() == target_span)
    {
        let parsed_for_decl = parsed_files
            .iter()
            .find(|p| p.source_id() == target_span.source_id());
        let ast_span = parsed_for_decl
            .and_then(|p| p.ast().items().get(decl.root()).ok())
            .map(|item| item.span());
        let mut header = extract_declaration_header(target_text, ast_span, target_span.start());
        if decl.kind() == SymbolKind::Function
            && let (Some(t), Some(call_args)) = (typed, ref_call_type_args)
            && let Some(callable) = t
                .signatures()
                .declaration(decl.id())
                .and_then(|s| s.callable())
            && let Some(substituted) = member_hover::format_substituted_top_level_call_hover(
                t, names, callable, call_args, &header,
            )
        {
            header = substituted;
        } else if let (Some(t), Some(call_args)) = (typed, ref_call_type_args)
            && let Some(nominal) = t
                .signatures()
                .declaration(decl.id())
                .and_then(|s| s.nominal())
            && let Some(substituted) = member_hover::format_substituted_nominal_construction_hover(
                t,
                names,
                decl.name(),
                nominal,
                call_args,
                &header,
                parsed_for_decl.map(|p| (p, decl.root())),
            )
        {
            header = substituted;
        }
        if matches!(decl.kind(), SymbolKind::Variable | SymbolKind::Constant)
            && let Some(parsed) = parsed_for_decl
            && let Some(span) = ast_span
            && is_unannotated_value_item(parsed, decl.root())
            && let Some(ty_text) = typed.and_then(|t| {
                let sig = t.signatures().declaration(decl.id())?;
                t.symbol_type(sig.symbol())
                    .and_then(|ty| format_unit_type(ty, t, names))
                    .or_else(|| format_unit_type(sig.ty(), t, names))
            })
            && span.start() <= target_span.end()
            && span.end() <= target_text.len()
        {
            let slice = &target_text[span.start()..span.end()];
            let lead_ws = slice.len() - slice.trim_start().len();
            let rel = target_span.end().saturating_sub(span.start() + lead_ws);
            if rel <= header.len() && header.is_char_boundary(rel) {
                header.insert_str(rel, &format!(": {ty_text}"));
            }
        }
        let docs = extract_leading_doc_comment(
            target_text,
            ast_span.map_or(target_span.start(), Span::start),
        );
        let fallback = if header.is_empty() {
            decl.name().to_owned()
        } else {
            header
        };
        return (Some(fallback), docs);
    }

    // 2. Local symbol (val/var/parameter/field/type param/member fun/etc.)
    if let Some(unit_names) = names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == target_unit)
        && let Some(symbol) = unit_names
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.span() == target_span)
    {
        if symbol.kind() == SymbolKind::Function {
            let ast_span = parsed_files
                .iter()
                .find(|p| p.source_id() == target_span.source_id())
                .and_then(|p| find_function_item_span(p, target_span));
            let raw_header = extract_declaration_header(target_text, ast_span, target_span.start());
            let substituted = typed.and_then(|t| {
                member_hover::format_substituted_member_hover(
                    t,
                    names,
                    target_span,
                    ref_receiver_type,
                    ref_call_type_args,
                    &raw_header,
                )
            });
            let header = substituted.unwrap_or(raw_header);
            if !header.is_empty() {
                let own_docs = extract_leading_doc_comment(
                    target_text,
                    ast_span.map_or(target_span.start(), Span::start),
                );
                let docs = override_hover::enrich_override_method_docs(
                    sources,
                    names,
                    typed,
                    parsed_files,
                    target_span,
                    own_docs,
                );
                return (Some(header), docs);
            }
        }
        if let Some(t) = typed {
            for owner_decl in names.index().declarations() {
                if let Some(owner_sig) = t.signatures().declaration(owner_decl.id())
                    && let Some(nominal) = owner_sig.nominal()
                    && let Some(case) = nominal
                        .enum_cases()
                        .iter()
                        .find(|c| c.name_span() == target_span)
                {
                    let instantiated = ref_expr_type
                        .and_then(|ty| unwrap_nominal_instance(ty, t, owner_decl.id()));
                    let (owner_text, subst) = match instantiated {
                        Some((owner_ty, args)) => (
                            format_unit_type(owner_ty, t, names)
                                .unwrap_or_else(|| owner_decl.name().to_owned()),
                            vec![nominal_type_substitutions(nominal, args)],
                        ),
                        None => (
                            format_unit_type(owner_sig.ty(), t, names)
                                .unwrap_or_else(|| owner_decl.name().to_owned()),
                            Vec::new(),
                        ),
                    };
                    let sig = if case.payloads().is_empty() {
                        format!("enum case {}: {owner_text}", case.name())
                    } else {
                        let params = case
                            .payloads()
                            .iter()
                            .map(|f| {
                                let ty =
                                    format_unit_type_with_substitutions(f.ty(), t, names, &subst)
                                        .unwrap_or_else(|| "?".to_owned());
                                format!("{}: {ty}", f.name())
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("enum case {}({params}): {owner_text}", case.name())
                    };
                    let docs = extract_leading_doc_comment(target_text, target_span.start());
                    return (Some(sig), docs);
                }
            }
        }
        let unit_symbol = UnitSymbolId::new(target_unit, symbol.id());
        let ty_suffix = if symbol.kind() == SymbolKind::TypeParameter {
            typed
                .and_then(
                    |t| match t.signatures().type_parameter(unit_symbol)?.bound() {
                        UnitTypeParameterBound::Interface(iface_ty) => {
                            format_unit_type(iface_ty, t, names).map(|b| format!(" : {b}"))
                        }
                        UnitTypeParameterBound::Capability(cap) => Some(format!(" : {cap:?}")),
                        UnitTypeParameterBound::Any | UnitTypeParameterBound::Error => None,
                    },
                )
                .unwrap_or_default()
        } else {
            typed
                .and_then(|t| {
                    let effective_ty = if symbol.kind() == SymbolKind::Field {
                        ref_expr_type.or_else(|| t.symbol_type(unit_symbol))
                    } else {
                        t.symbol_type(unit_symbol)
                    };
                    effective_ty.and_then(|ty| format_unit_type(ty, t, names))
                })
                .map(|ty| format!(": {ty}"))
                .unwrap_or_default()
        };
        let prefix = match symbol.kind() {
            SymbolKind::Variable => {
                variable_declared_prefix(parsed_files, target_span, target_text)
            }
            SymbolKind::Constant => "const val",
            SymbolKind::Function => "fun",
            SymbolKind::Field => "field",
            SymbolKind::ValueParameter => {
                match parameter_declared_mode(target_text, target_span.start()) {
                    "own " => "param own",
                    "inout " => "param inout",
                    _ => "param",
                }
            }
            SymbolKind::LambdaParameter => {
                match typed.and_then(|t| t.body_parameter_mode(unit_symbol)) {
                    Some(ParameterMode::Value) => "lambda param own",
                    Some(ParameterMode::Inout) => "lambda param inout",
                    Some(ParameterMode::Borrow) | None => "lambda param",
                }
            }
            SymbolKind::ForBinding => "for",
            SymbolKind::DestructuringBinding => "val",
            SymbolKind::TypeParameter => "type param",
            SymbolKind::Classifier => "type",
            SymbolKind::EnumVariant => "enum case",
            _ => "symbol",
        };
        let docs = extract_leading_doc_comment(target_text, target_span.start());
        return (Some(format!("{prefix} {}{ty_suffix}", symbol.name())), docs);
    }

    (None, None)
}

fn unwrap_nominal_instance(
    mut ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    target_decl: lang_frontend::name_resolution::DeclarationId,
) -> Option<(UnitTypeId, &[UnitTypeId])> {
    for _ in 0..8 {
        match typed.types().get(ty)? {
            UnitTypeKind::EnumCase { root, .. }
            | UnitTypeKind::Nullable(root)
            | UnitTypeKind::StaticSelf(root)
            | UnitTypeKind::Function {
                return_type: root, ..
            } => ty = *root,
            UnitTypeKind::Nominal {
                declaration,
                arguments,
            } if *declaration == target_decl => return Some((ty, arguments.as_slice())),
            _ => return None,
        }
    }
    None
}

fn is_unannotated_value_item(parsed: &ParsedFile, root: lang_frontend::ast::ItemId) -> bool {
    let Ok(node) = parsed.ast().items().get(root) else {
        return false;
    };
    let payload = match node.payload() {
        Item::Modified { declaration, .. } => parsed
            .ast()
            .items()
            .get(*declaration)
            .ok()
            .map(|n| n.payload()),
        other => Some(other),
    };
    matches!(
        payload,
        Some(Item::Variable { type_ref: None, .. } | Item::Constant { type_ref: None, .. })
    )
}

fn has_explicit_type_annotation(non_trivia_tokens: &[Lexeme], after_name_offset: usize) -> bool {
    let idx = non_trivia_tokens.partition_point(|l| l.span().start() < after_name_offset);
    matches!(
        non_trivia_tokens.get(idx).map(|l| l.kind()),
        Some(LexemeKind::Token(TokenKind::Symbol(Symbol::Colon)))
    )
}

fn position_in_range(pos: Position, range: Range) -> bool {
    crate::ide_features_kernel::position_in_range_coords(
        (pos.line, pos.character),
        (range.start.line, range.start.character),
        (range.end.line, range.end.character),
    )
}

fn variable_declared_prefix(
    parsed_files: &[ParsedFile],
    name_span: Span,
    text: &str,
) -> &'static str {
    if let Some(parsed) = parsed_files
        .iter()
        .find(|p| p.source_id() == name_span.source_id())
    {
        for (_, node) in parsed.ast().items().iter() {
            if let Item::Variable {
                kind,
                name: NameMarker::Present(span),
                ..
            } = node.payload()
                && *span == name_span
            {
                return match kind {
                    VariableKind::Var => "var",
                    VariableKind::BorrowVal(_) => "borrow val",
                    VariableKind::Val => "val",
                };
            }
        }
    }
    if matches!(
        preceding_non_trivia_token(text, name_span.start()).map(|(kind, _)| kind),
        Some(LexemeKind::Token(TokenKind::Keyword(Keyword::Var)))
    ) {
        "var"
    } else {
        "val"
    }
}

fn parameter_declared_mode(text: &str, name_start: usize) -> &'static str {
    match preceding_non_trivia_token(text, name_start) {
        Some((LexemeKind::Token(TokenKind::Identifier), "own")) => "own ",
        Some((LexemeKind::Token(TokenKind::Identifier), "inout")) => "inout ",
        _ => "",
    }
}

fn preceding_non_trivia_token(text: &str, offset: usize) -> Option<(LexemeKind, &str)> {
    let prefix = &text[..offset];
    let mut map = SourceMap::new();
    let sid = map.add_source("<decl-kw>", prefix).ok()?;
    let lexed = lex(&map, sid).ok()?;
    let prev = lexed
        .lexemes()
        .iter()
        .rev()
        .find(|l| !matches!(l.kind(), LexemeKind::Trivia(_) | LexemeKind::Eof))?;
    let span = prev.span();
    Some((prev.kind(), prefix.get(span.start()..span.end())?))
}

fn find_function_item_span(parsed: &ParsedFile, name_span: Span) -> Option<Span> {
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
            if best.is_none_or(|b| span.len() > b.len()) {
                best = Some(span);
            }
        }
    }
    best
}

fn extract_declaration_header(text: &str, ast_span: Option<Span>, name_offset: usize) -> String {
    let (start, bound_end) = match ast_span {
        Some(span) if span.start() <= span.end() && span.end() <= text.len() => {
            (span.start(), span.end())
        }
        _ => (
            text[..name_offset].rfind('\n').map_or(0, |i| i + 1),
            text.len(),
        ),
    };
    let rest = &text[start..bound_end];
    let mut map = SourceMap::new();
    let Ok(sid) = map.add_source("<hover>", rest) else {
        return String::new();
    };
    let Ok(lexed) = lex(&map, sid) else {
        return String::new();
    };
    let mut scan_state = crate::ide_features_kernel::DeclHeaderScanState::default();
    let mut end = rest.len();
    for lexeme in lexed.lexemes() {
        let tok = match lexeme.kind() {
            LexemeKind::Token(TokenKind::Keyword(
                Keyword::Val | Keyword::Var | Keyword::Const | Keyword::Typealias,
            )) => crate::ide_features_kernel::DeclHeaderToken::ValueDeclKw,
            LexemeKind::Token(TokenKind::Keyword(
                Keyword::Fun
                | Keyword::Class
                | Keyword::Interface
                | Keyword::Object
                | Keyword::Enum,
            )) => crate::ide_features_kernel::DeclHeaderToken::CallableOrTypeDeclKw,
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => {
                crate::ide_features_kernel::DeclHeaderToken::LeftParen
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => {
                crate::ide_features_kernel::DeclHeaderToken::RightParen
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Less)) => {
                crate::ide_features_kernel::DeclHeaderToken::Less
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)) => {
                crate::ide_features_kernel::DeclHeaderToken::Greater
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => {
                crate::ide_features_kernel::DeclHeaderToken::LeftBrace
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Equal)) => {
                crate::ide_features_kernel::DeclHeaderToken::Equal
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Semicolon)) => {
                crate::ide_features_kernel::DeclHeaderToken::Semicolon
            }
            LexemeKind::Trivia(_)
                if rest[lexeme.span().start()..lexeme.span().end()].contains('\n') =>
            {
                crate::ide_features_kernel::DeclHeaderToken::NewlineTrivia
            }
            _ => crate::ide_features_kernel::DeclHeaderToken::Other,
        };
        if crate::ide_features_kernel::step_decl_header_scan(&mut scan_state, tok) {
            end = lexeme.span().start();
            break;
        }
    }
    rest[..end].trim().to_owned()
}

fn extract_leading_doc_comment(text: &str, name_offset: usize) -> Option<String> {
    doc_comments::extract_leading_doc_comment(text, name_offset)
}

/// 为单个泛型 nominal 实例构造单层类型参数替换表（调用方按作用域边界分层传递以实现并行替换）。
pub(crate) fn nominal_type_substitutions(
    nominal: &UnitNominalSignature,
    arguments: &[UnitTypeId],
) -> BTreeMap<UnitSymbolId, UnitTypeId> {
    nominal
        .type_parameters()
        .iter()
        .copied()
        .zip(arguments.iter().copied())
        .collect()
}

/// 将 `UnitTypeId` 格式化为可读的 Koven 类型文本；错误/未决类型返回 `None`。
pub(crate) fn format_unit_type(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
) -> Option<String> {
    format_unit_type_depth(ty, typed, names, &[], None, &[], false, 0)
}

/// 按由内向外的分层替换表并行格式化 `UnitTypeId`（每层替换只向更外层继续，避免自指 `T -> T` 递归溢出）。
pub(crate) fn format_unit_type_with_substitutions(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
) -> Option<String> {
    format_unit_type_depth(ty, typed, names, substitutions, None, &[], false, 0)
}

/// 在分层 `UnitTypeId` 替换之外叠加显式类型实参文本替换（用于未闭合泛型调用恢复路径）。
pub(crate) fn format_unit_type_with_text_substitutions(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
    text_substitutions: &BTreeMap<UnitSymbolId, String>,
) -> Option<String> {
    format_unit_type_depth(
        ty,
        typed,
        names,
        substitutions,
        Some(text_substitutions),
        &[],
        false,
        0,
    )
}

/// 供签名键比较使用的规范化格式化：将方法级泛型类型参数按位置规范化为 `#0`、`#1`…，并保留名义类型声明身份以区分跨包同名类型。
pub(crate) fn format_unit_type_for_signature_key(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
    method_type_params: &[UnitSymbolId],
) -> Option<String> {
    format_unit_type_depth(
        ty,
        typed,
        names,
        substitutions,
        None,
        method_type_params,
        true,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
fn format_unit_type_depth(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    substitutions: &[BTreeMap<UnitSymbolId, UnitTypeId>],
    text_substitutions: Option<&BTreeMap<UnitSymbolId, String>>,
    method_type_params: &[UnitSymbolId],
    canonical_identity: bool,
    depth: usize,
) -> Option<String> {
    if crate::ide_features_kernel::type_format_depth_exceeded(depth) {
        return Some("...".to_owned());
    }
    match typed.types().get(ty)? {
        UnitTypeKind::Builtin(b) => Some(format!("{b:?}")),
        UnitTypeKind::Nullable(inner) => {
            let inner_text = format_unit_type_depth(
                *inner,
                typed,
                names,
                substitutions,
                text_substitutions,
                method_type_params,
                canonical_identity,
                depth + 1,
            )?;
            if matches!(
                typed.types().get(*inner),
                Some(UnitTypeKind::Function { .. })
            ) {
                Some(format!("({inner_text})?"))
            } else {
                Some(format!("{inner_text}?"))
            }
        }
        UnitTypeKind::Function {
            move_only,
            parameters,
            return_type,
        } => {
            let mut params = Vec::with_capacity(parameters.len());
            for p in parameters {
                let pt = format_unit_type_depth(
                    p.ty(),
                    typed,
                    names,
                    substitutions,
                    text_substitutions,
                    method_type_params,
                    canonical_identity,
                    depth + 1,
                )?;
                let mode = match p.mode() {
                    ParameterMode::Value => "own ",
                    ParameterMode::Borrow => "",
                    ParameterMode::Inout => "inout ",
                };
                params.push(format!("{mode}{pt}"));
            }
            let ret = format_unit_type_depth(
                *return_type,
                typed,
                names,
                substitutions,
                text_substitutions,
                method_type_params,
                canonical_identity,
                depth + 1,
            )?;
            let prefix = if *move_only { "move " } else { "" };
            Some(format!("{prefix}({}) -> {ret}", params.join(", ")))
        }
        UnitTypeKind::Nominal {
            declaration,
            arguments,
        } => {
            let base = if canonical_identity {
                format!("decl#{declaration:?}")
            } else {
                names
                    .index()
                    .declarations()
                    .iter()
                    .find(|d| d.id() == *declaration)
                    .map_or("?", |d| d.name())
                    .to_owned()
            };
            if arguments.is_empty() {
                Some(base)
            } else {
                let mut args = Vec::with_capacity(arguments.len());
                for arg in arguments {
                    args.push(format_unit_type_depth(
                        *arg,
                        typed,
                        names,
                        substitutions,
                        text_substitutions,
                        method_type_params,
                        canonical_identity,
                        depth + 1,
                    )?);
                }
                Some(format!("{base}<{}>", args.join(", ")))
            }
        }
        UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        } => {
            let base = format!("{constructor:?}");
            if arguments.is_empty() {
                Some(base)
            } else {
                let mut args = Vec::with_capacity(arguments.len());
                for arg in arguments {
                    args.push(format_unit_type_depth(
                        *arg,
                        typed,
                        names,
                        substitutions,
                        text_substitutions,
                        method_type_params,
                        canonical_identity,
                        depth + 1,
                    )?);
                }
                Some(format!("{base}<{}>", args.join(", ")))
            }
        }
        UnitTypeKind::EnumCase { root, .. } => format_unit_type_depth(
            *root,
            typed,
            names,
            substitutions,
            text_substitutions,
            method_type_params,
            canonical_identity,
            depth + 1,
        ),
        UnitTypeKind::TypeParameter(sym) => {
            if let Some((first, rest)) = substitutions.split_first() {
                if let Some(&target) = first.get(sym) {
                    return format_unit_type_depth(
                        target,
                        typed,
                        names,
                        rest,
                        text_substitutions,
                        method_type_params,
                        canonical_identity,
                        depth + 1,
                    );
                }
                return format_unit_type_depth(
                    ty,
                    typed,
                    names,
                    rest,
                    text_substitutions,
                    method_type_params,
                    canonical_identity,
                    depth,
                );
            }
            if let Some(text_target) = text_substitutions.and_then(|map| map.get(sym)) {
                return Some(text_target.clone());
            }
            if let Some(idx) = method_type_params.iter().position(|tp| tp == sym) {
                return Some(format!("#{idx}"));
            }
            if canonical_identity {
                return Some(format!("tp#{sym:?}"));
            }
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
            Some(name.to_owned())
        }
        UnitTypeKind::StaticSelf(_) => Some("Self".to_owned()),
        UnitTypeKind::Capability(cap) => Some(format!("{cap:?}")),
        UnitTypeKind::IntegerLiteral(_) | UnitTypeKind::Deferred(_) | UnitTypeKind::Error => None,
    }
}
