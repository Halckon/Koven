//! 调用与构造点具名实参补全（SPEC-0392 §834）。

use std::collections::BTreeSet;

use lang_frontend::{
    lexer::{Keyword, Lexeme, LexemeKind, Symbol, TokenKind},
    name_resolution::SourceUnitId,
    parser::{Item, NameMarker, ParameterModeMarker, ParsedFile},
    source::SourceId,
};
use lsp_types::{CompletionItem, CompletionItemKind, ParameterLabel};

use crate::{
    scope_query::{non_trivia_tokens_through, skip_angle_brackets_backwards},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

/// 在调用或构造点实参起始位置提供尚未填写的具名实参补全项（如 `host =` -> 插入 `"host = "`）。
pub(super) fn named_argument_completions(
    snapshot: &UnitAnalysisSnapshot,
    source_unit: SourceUnitId,
    source_id: SourceId,
    offset: usize,
    prefix: &str,
) -> Vec<CompletionItem> {
    let sources = snapshot.name_snapshot().sources();
    let Ok(text) = sources.source_text(source_id) else {
        return Vec::new();
    };
    let clamped = offset.min(text.len());
    let tokens = non_trivia_tokens_through(sources, source_id, clamped);

    // 1. Locate innermost unclosed `(` and top-level `,` before cursor.
    let mut scan_state = crate::signature_help_kernel::SignatureScanState::default();
    let mut open_paren_idx = None;
    let mut last_top_comma_idx = None;
    let mut idx = tokens.len();
    while idx > 0 {
        idx -= 1;
        let kind = tokens[idx].kind();
        if matches!(kind, LexemeKind::Token(TokenKind::Symbol(Symbol::Greater)))
            && scan_state.is_top_level()
            && matches!(
                tokens.get(idx + 1).map(|t| t.kind()),
                Some(LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)))
            )
        {
            if let Some(lt_idx) = skip_angle_brackets_backwards(&tokens, idx) {
                idx = lt_idx;
            }
            continue;
        }
        let scan_tok = crate::signature_help_kernel::classify_signature_scan_token(kind);
        match crate::signature_help_kernel::step_signature_scan(&mut scan_state, scan_tok) {
            crate::signature_help_kernel::SignatureScanOutcome::FoundOpenParen => {
                open_paren_idx = Some(idx);
                break;
            }
            crate::signature_help_kernel::SignatureScanOutcome::TopLevelComma => {
                if last_top_comma_idx.is_none() {
                    last_top_comma_idx = Some(idx);
                }
            }
            crate::signature_help_kernel::SignatureScanOutcome::Continue => {}
        }
    }
    let Some(open_idx) = open_paren_idx else {
        return Vec::new();
    };
    let Some(callee_idx) = find_callee_token_before_paren(&tokens, open_idx) else {
        return Vec::new();
    };

    // 2. Reject declaration parameter lists (`fun foo(`, `fun <T> foo(`, `class Foo(`, etc.).
    let parsed_files = snapshot.name_snapshot().parsed_files();
    let parsed_file = parsed_files.iter().find(|p| p.source_id() == source_id);
    if is_declaration_paren_header(&tokens, callee_idx, parsed_file) {
        return Vec::new();
    }

    // 3. Ensure cursor sits at argument-start position (either empty or typing the name before `=`).
    let arg_start_tok_idx = last_top_comma_idx.map_or(open_idx + 1, |i| i + 1);
    let current_arg_tokens = &tokens[arg_start_tok_idx..];
    let all_tokens = non_trivia_tokens_through(sources, source_id, text.len());
    match current_arg_tokens {
        [] => {}
        [single]
            if single.span().start() <= clamped
                && clamped <= single.span().end()
                && matches!(
                    single.kind(),
                    LexemeKind::Token(TokenKind::Identifier | TokenKind::Keyword(_))
                ) =>
        {
            let full_idx = all_tokens.partition_point(|t| t.span().start() < single.span().start());
            let followed_by_eq = all_tokens.get(full_idx + 1).is_some_and(|t| {
                matches!(
                    t.kind(),
                    LexemeKind::Token(TokenKind::Symbol(Symbol::Equal))
                )
            });
            if followed_by_eq {
                return Vec::new();
            }
        }
        _ => return Vec::new(),
    }

    // 4. Count preceding positional arguments and collect already-used named arguments.
    let prior_slice = last_top_comma_idx.map_or(&[][..], |comma| &tokens[open_idx + 1..comma]);
    let positional_count = count_preceding_positional_args(prior_slice);
    let already_used = collect_used_named_args(
        &all_tokens,
        tokens[open_idx].span().end(),
        &tokens[open_idx + 1..],
        text,
    );

    // 5. Gather parameter lists from full semantic signatureHelp, falling back to AST when another
    //    line in the same file blocks type-checking recovery.
    let mut candidate_sigs: Vec<Vec<(String, String)>> = Vec::new();
    if let Some(help) =
        crate::signature_help::signature_help_at(snapshot, source_unit, source_id, clamped)
    {
        for sig in help.signatures {
            let Some(params) = sig.parameters else {
                continue;
            };
            let mut parsed_params = Vec::with_capacity(params.len());
            for param in params {
                let ParameterLabel::Simple(label) = param.label else {
                    continue;
                };
                if let Some(name) = extract_param_name_from_label(&label) {
                    parsed_params.push((name.to_owned(), label));
                } else {
                    parsed_params.push((String::new(), label));
                }
            }
            if !parsed_params.is_empty() {
                candidate_sigs.push(parsed_params);
            }
        }
    }

    if candidate_sigs.is_empty() {
        let is_dot_call = callee_idx >= 2
            && crate::signature_help_kernel::is_dot_call_separator(tokens[callee_idx - 1].kind());
        if !is_dot_call {
            let callee_tok = tokens[callee_idx];
            let callee_name = &text[callee_tok.span().start()..callee_tok.span().end()];
            collect_ast_fallback_signatures(
                parsed_files,
                sources,
                callee_name,
                &mut candidate_sigs,
            );
        }
    }

    if candidate_sigs.is_empty() {
        return Vec::new();
    }

    // Prefer overloads compatible with already-used named arguments.
    let matches_used = |params: &[(String, String)]| {
        already_used
            .iter()
            .all(|used| params.iter().any(|(p, _)| p == used))
    };
    let any_matches_used = candidate_sigs.iter().any(|s| matches_used(s));

    let prefix_lower = prefix.to_ascii_lowercase();
    let mut emitted: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for sig_params in candidate_sigs {
        if any_matches_used && !matches_used(&sig_params) {
            continue;
        }
        for (param_idx, (name, detail)) in sig_params.into_iter().enumerate() {
            if param_idx < positional_count
                || name.is_empty()
                || name == "_"
                || already_used.contains(name.as_str())
                || (!prefix_lower.is_empty()
                    && !name.to_ascii_lowercase().starts_with(&prefix_lower))
                || !emitted.insert(name.clone())
            {
                continue;
            }
            out.push(CompletionItem {
                label: format!("{name} ="),
                kind: Some(CompletionItemKind::PROPERTY),
                detail: Some(detail),
                sort_text: Some(format!("00_{param_idx:03}_{name}")),
                filter_text: Some(name.clone()),
                insert_text: Some(format!("{name} = ")),
                ..CompletionItem::default()
            });
        }
    }
    out
}

fn find_callee_token_before_paren(tokens: &[Lexeme], open_paren_idx: usize) -> Option<usize> {
    let mut idx = open_paren_idx.checked_sub(1)?;
    if matches!(
        tokens[idx].kind(),
        LexemeKind::Token(TokenKind::Symbol(Symbol::Greater))
    ) {
        let lt_idx = skip_angle_brackets_backwards(tokens, idx)?;
        idx = lt_idx.checked_sub(1)?;
    }
    matches!(tokens[idx].kind(), LexemeKind::Token(TokenKind::Identifier)).then_some(idx)
}

fn is_declaration_paren_header(
    tokens: &[Lexeme],
    callee_idx: usize,
    parsed_file: Option<&ParsedFile>,
) -> bool {
    let callee_span = tokens[callee_idx].span();
    if let Some(parsed) = parsed_file {
        for (_, node) in parsed.ast().items().iter() {
            match node.payload() {
                Item::Function {
                    name: NameMarker::Present(s),
                    ..
                } if *s == callee_span => return true,
                Item::Classifier(c) => {
                    if matches!(c.name, NameMarker::Present(s) if s == callee_span) {
                        return true;
                    }
                    if let Some(body) = &c.body
                        && body
                            .variants
                            .iter()
                            .any(|v| matches!(v.name, NameMarker::Present(s) if s == callee_span))
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    let Some(mut prev_idx) = callee_idx.checked_sub(1) else {
        return false;
    };
    if matches!(
        tokens[prev_idx].kind(),
        LexemeKind::Token(TokenKind::Symbol(Symbol::Greater))
    ) {
        let Some(lt_idx) = skip_angle_brackets_backwards(tokens, prev_idx) else {
            return false;
        };
        let Some(before_lt) = lt_idx.checked_sub(1) else {
            return false;
        };
        prev_idx = before_lt;
    }
    matches!(
        tokens[prev_idx].kind(),
        LexemeKind::Token(TokenKind::Keyword(
            Keyword::Fun | Keyword::Class | Keyword::Interface | Keyword::Object | Keyword::Enum
        ))
    )
}

fn count_preceding_positional_args(tokens_before_cursor_comma: &[Lexeme]) -> usize {
    if tokens_before_cursor_comma.is_empty() {
        return 0;
    }
    let mut count = 0usize;
    let mut start = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    let mut check_slice = |slice: &[Lexeme]| {
        if slice.is_empty() {
            return;
        }
        let is_named = matches!(
            slice,
            [first, second, ..]
                if crate::signature_help_kernel::is_named_argument_prefix(
                    first.kind(),
                    second.kind(),
                )
        );
        if !is_named {
            count += 1;
        }
    };
    for (i, tok) in tokens_before_cursor_comma.iter().enumerate() {
        match tok.kind() {
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => paren += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => {
                paren = paren.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket)) => bracket += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBracket)) => {
                bracket = bracket.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => brace += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBrace)) => {
                brace = brace.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Comma))
                if paren == 0 && bracket == 0 && brace == 0 =>
            {
                check_slice(&tokens_before_cursor_comma[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    check_slice(&tokens_before_cursor_comma[start..]);
    count
}

fn collect_used_named_args<'a>(
    all_tokens: &[Lexeme],
    open_paren_end: usize,
    cursor_tokens_after_open: &[Lexeme],
    text: &'a str,
) -> BTreeSet<&'a str> {
    let full_after_open = all_tokens.partition_point(|t| t.span().start() < open_paren_end);
    let after_open = &all_tokens[full_after_open..];
    let slice = find_matching_close_paren(after_open)
        .map(|close_idx| &after_open[..close_idx])
        .unwrap_or(cursor_tokens_after_open);
    let mut used = BTreeSet::new();
    let mut start = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    let mut record = |arg: &[Lexeme]| {
        if let [first, second, ..] = arg
            && crate::signature_help_kernel::is_named_argument_prefix(first.kind(), second.kind())
            && first.span().end() <= text.len()
        {
            used.insert(&text[first.span().start()..first.span().end()]);
        }
    };
    for (i, tok) in slice.iter().enumerate() {
        match tok.kind() {
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => paren += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => {
                if paren == 0 {
                    record(&slice[start..i]);
                    return used;
                }
                paren -= 1;
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket)) => bracket += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBracket)) => {
                bracket = bracket.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => brace += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBrace)) => {
                brace = brace.saturating_sub(1);
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::Comma))
                if paren == 0 && bracket == 0 && brace == 0 =>
            {
                record(&slice[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    record(&slice[start..]);
    used
}

fn find_matching_close_paren(tokens_after_open: &[Lexeme]) -> Option<usize> {
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    for (i, tok) in tokens_after_open.iter().enumerate() {
        match tok.kind() {
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftParen)) => paren += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightParen)) => {
                if paren == 0 {
                    return (bracket == 0 && brace == 0).then_some(i);
                }
                paren -= 1;
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBracket)) => bracket += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBracket)) => {
                if bracket == 0 {
                    return None;
                }
                bracket -= 1;
            }
            LexemeKind::Token(TokenKind::Symbol(Symbol::LeftBrace)) => brace += 1,
            LexemeKind::Token(TokenKind::Symbol(Symbol::RightBrace)) => {
                if brace == 0 {
                    return None;
                }
                brace -= 1;
            }
            _ => {}
        }
    }
    None
}

fn extract_param_name_from_label(label: &str) -> Option<&str> {
    let (lhs, _) = label.split_once(':')?;
    let trimmed = lhs.trim();
    let name = trimmed
        .strip_prefix("inout ")
        .or_else(|| trimmed.strip_prefix("own "))
        .or_else(|| trimmed.strip_prefix("borrow "))
        .unwrap_or(trimmed)
        .trim();
    (!name.is_empty()).then_some(name)
}

fn collect_ast_fallback_signatures(
    parsed_files: &[ParsedFile],
    sources: &lang_frontend::source::SourceMap,
    callee_name: &str,
    out: &mut Vec<Vec<(String, String)>>,
) {
    for parsed in parsed_files {
        let mut member_ids: BTreeSet<usize> = BTreeSet::new();
        for (_, node) in parsed.ast().items().iter() {
            match node.payload() {
                Item::Classifier(c) => {
                    if let Some(body) = &c.body {
                        for m in &body.members {
                            member_ids.insert(m.index());
                        }
                    }
                }
                Item::Companion(comp) => {
                    for m in &comp.body.members {
                        member_ids.insert(m.index());
                    }
                }
                Item::Modified { declaration, .. } => {
                    member_ids.insert(declaration.index());
                }
                _ => {}
            }
        }
        for (item_id, mut node) in parsed.ast().items().iter() {
            if member_ids.contains(&item_id.index()) {
                continue;
            }
            if let Item::Modified { declaration, .. } = node.payload() {
                let Ok(inner) = parsed.ast().items().get(*declaration) else {
                    continue;
                };
                node = inner;
            }
            match node.payload() {
                Item::Function {
                    name: NameMarker::Present(name_span),
                    parameters,
                    ..
                } if sources.slice(*name_span) == Ok(callee_name) => {
                    let mut params = Vec::with_capacity(parameters.len());
                    for p in parameters {
                        if let NameMarker::Present(pspan) = p.name
                            && let Ok(pname) = sources.slice(pspan)
                        {
                            let ty_text = parsed
                                .ast()
                                .type_refs()
                                .get(p.type_ref)
                                .ok()
                                .and_then(|n| sources.slice(n.span()).ok())
                                .unwrap_or("?");
                            let mode = match p.mode_marker {
                                Some(ParameterModeMarker::Own(_)) => "own ",
                                Some(ParameterModeMarker::Inout(_)) => "inout ",
                                Some(ParameterModeMarker::Borrow(_)) | None => "",
                            };
                            params.push((pname.to_owned(), format!("{mode}{pname}: {ty_text}")));
                        }
                    }
                    if !params.is_empty() {
                        out.push(params);
                    }
                }
                Item::Classifier(c) if matches!(c.name, NameMarker::Present(ns) if sources.slice(ns) == Ok(callee_name)) => {
                    if let Some(ctor) = &c.primary_constructor {
                        let mut params = Vec::with_capacity(ctor.fields.len());
                        for f in &ctor.fields {
                            if let NameMarker::Present(fspan) = f.name
                                && let Ok(fname) = sources.slice(fspan)
                            {
                                let ty_text = parsed
                                    .ast()
                                    .type_refs()
                                    .get(f.type_ref)
                                    .ok()
                                    .and_then(|n| sources.slice(n.span()).ok())
                                    .unwrap_or("?");
                                params.push((fname.to_owned(), format!("{fname}: {ty_text}")));
                            }
                        }
                        if !params.is_empty() {
                            out.push(params);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
