//! 语法恢复诊断 QuickFix：`L0026`/`L0036`/`L0044`（尾随逗号）、`L0077`（旧式 `companion object`）、`L0022`（`const` 后缺失/误写 `val`）与 `L0054`（通配导入别名）（SPEC-0392 §835、§837）。

use lang_frontend::{
    parser::{Expression, Item, NameMarker, ParameterModeMarker, ParsedFile},
    source::{SourceId, SourceMap},
};
use lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Range, TextEdit, Uri};

use super::ranges_overlap;
use crate::{
    position_adapter::{PositionMappingError, span_range, utf16_position},
    unit_analysis_snapshot::UnitAnalysisSnapshot,
};

const EXPECTED_VAL_AFTER_CONST_CODE: &str = "L0022";
const UNSUPPORTED_TRAILING_COMMA_CODE: &str = "L0026";
const UNSUPPORTED_PARAMETER_DEFAULT_CODE: &str = "L0027";
const UNSUPPORTED_ARGUMENT_EMPTY_ELEMENT_CODE: &str = "L0035";
const UNSUPPORTED_ARGUMENT_TRAILING_COMMA_CODE: &str = "L0036";
const INVALID_ARGUMENT_MODE_ORDERING_CODE: &str = "L0037";
const DUPLICATE_ARGUMENT_MODE_CODE: &str = "L0038";
const DUPLICATE_PARAMETER_MODE_CODE: &str = "L0039";
const UNSUPPORTED_DESTRUCTURING_TRAILING_COMMA_CODE: &str = "L0044";
const MISPLACED_PACKAGE_DIRECTIVE_CODE: &str = "L0051";
const MISPLACED_IMPORT_DIRECTIVE_CODE: &str = "L0052";
const WILDCARD_IMPORT_ALIAS_CODE: &str = "L0054";
const INVALID_DECLARATION_MODIFIER_CODE: &str = "L0076";
const UNSUPPORTED_CLASS_FAMILY_FORM_CODE: &str = "L0077";

#[allow(clippy::too_many_arguments)]
pub(super) fn add_syntax_quickfixes(
    snapshot: &UnitAnalysisSnapshot,
    parsed: Option<&ParsedFile>,
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    uri: &Uri,
    doc_version: Option<i32>,
    requested_range: Range,
    supports_document_changes: bool,
    actions: &mut Vec<CodeActionOrCommand>,
) -> Result<(), PositionMappingError> {
    for diag in snapshot.diagnostics() {
        if diag.primary_span().source_id() != source_id {
            continue;
        }
        let code = diag.code().to_string();
        let diag_range = span_range(sources, diag.primary_span())?;
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        match code.as_str() {
            UNSUPPORTED_TRAILING_COMMA_CODE
            | UNSUPPORTED_ARGUMENT_TRAILING_COMMA_CODE
            | UNSUPPORTED_DESTRUCTURING_TRAILING_COMMA_CODE => {
                if sources.slice(diag.primary_span()) == Ok(",") {
                    let edit = super::build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(diag_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Remove trailing comma".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            UNSUPPORTED_ARGUMENT_EMPTY_ELEMENT_CODE => {
                let span = diag.primary_span();
                if sources.slice(span) == Ok(",") && span.end() <= text.len() {
                    let bytes = text.as_bytes();
                    let mut start = span.start();
                    let mut end = span.end();
                    let mut trailing = end;
                    while trailing < bytes.len() && matches!(bytes[trailing], b' ' | b'\t') {
                        trailing += 1;
                    }
                    if trailing > end {
                        end = trailing;
                    } else {
                        while start > 0 && matches!(bytes[start - 1], b' ' | b'\t') {
                            start -= 1;
                        }
                    }
                    let del_range = Range::new(
                        utf16_position(sources, source_id, start)?,
                        utf16_position(sources, source_id, end)?,
                    );
                    let edit = super::build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(del_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Remove empty argument".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            EXPECTED_VAL_AFTER_CONST_CODE => {
                let Some(parsed) = parsed else {
                    continue;
                };
                let diag_span = diag.primary_span();
                let matched_const = parsed.ast().items().iter().find_map(|(_, node)| {
                    if let Item::Constant {
                        const_span,
                        val_marker,
                        ..
                    } = node.payload()
                    {
                        match val_marker {
                            NameMarker::Missing(missing)
                                if missing.start() == diag_span.start() =>
                            {
                                Some((*const_span, *val_marker))
                            }
                            NameMarker::Error(err_span) if *err_span == diag_span => {
                                Some((*const_span, *val_marker))
                            }
                            _ => None,
                        }
                    } else {
                        None
                    }
                });
                let Some((const_span, val_marker)) = matched_const else {
                    continue;
                };
                match val_marker {
                    NameMarker::Missing(missing) => {
                        let next_var_span = lang_frontend::lexer::lex(sources, source_id)
                            .ok()
                            .and_then(|lexed| {
                                lexed.lexemes().iter().find_map(|tok| {
                                    (tok.span().start() == missing.start()
                                        && matches!(
                                            tok.kind(),
                                            lang_frontend::lexer::LexemeKind::Token(
                                                lang_frontend::lexer::TokenKind::Keyword(
                                                    lang_frontend::lexer::Keyword::Var
                                                )
                                            )
                                        ))
                                    .then_some(tok.span())
                                })
                            });
                        if let Some(var_span) = next_var_span {
                            let var_range = span_range(sources, var_span)?;
                            let edit = super::build_single_file_edit(
                                uri,
                                doc_version,
                                TextEdit::new(var_range, "val".to_owned()),
                                supports_document_changes,
                            );
                            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                                title: "Replace with 'val'".to_owned(),
                                kind: Some(CodeActionKind::QUICKFIX),
                                is_preferred: Some(true),
                                edit: Some(edit),
                                ..CodeAction::default()
                            }));
                        } else {
                            let insert_pos = utf16_position(sources, source_id, missing.start())?;
                            let replacement = if const_span.end() < missing.start() {
                                "val "
                            } else {
                                " val"
                            };
                            let edit = super::build_single_file_edit(
                                uri,
                                doc_version,
                                TextEdit::new(
                                    Range::new(insert_pos, insert_pos),
                                    replacement.to_owned(),
                                ),
                                supports_document_changes,
                            );
                            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                                title: "Insert 'val' after 'const'".to_owned(),
                                kind: Some(CodeActionKind::QUICKFIX),
                                is_preferred: Some(true),
                                edit: Some(edit),
                                ..CodeAction::default()
                            }));
                        }
                    }
                    NameMarker::Error(err_span) => {
                        let err_range = span_range(sources, err_span)?;
                        let edit = super::build_single_file_edit(
                            uri,
                            doc_version,
                            TextEdit::new(err_range, "val".to_owned()),
                            supports_document_changes,
                        );
                        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                            title: "Replace with 'val'".to_owned(),
                            kind: Some(CodeActionKind::QUICKFIX),
                            is_preferred: Some(true),
                            edit: Some(edit),
                            ..CodeAction::default()
                        }));
                    }
                    NameMarker::Present(_) => {}
                }
            }
            WILDCARD_IMPORT_ALIAS_CODE => {
                let Some(parsed) = parsed else {
                    continue;
                };
                let diag_span = diag.primary_span();
                let matched = parsed.imports().iter().find_map(|imp| {
                    let ws = imp.wildcard_span?;
                    if ws.end() <= diag_span.start() && diag_span.end() <= imp.span.end() {
                        Some((ws.end(), imp.span.end()))
                    } else {
                        None
                    }
                });
                let Some((start, end)) = matched else {
                    continue;
                };
                if start <= end && end <= text.len() {
                    let del_range = Range::new(
                        utf16_position(sources, source_id, start)?,
                        utf16_position(sources, source_id, end)?,
                    );
                    let edit = super::build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(del_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Remove alias from wildcard import".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            UNSUPPORTED_CLASS_FAMILY_FORM_CODE => {
                let Some(parsed) = parsed else {
                    continue;
                };
                let matches_legacy_companion_object =
                    parsed.ast().items().iter().any(|(_, node)| {
                        matches!(
                            node.payload(),
                            Item::Companion(c)
                                if !c.object_span.is_empty() && c.object_span == diag.primary_span()
                        )
                    });
                if matches_legacy_companion_object {
                    let span = diag.primary_span();
                    let bytes = text.as_bytes();
                    let mut start = span.start();
                    let mut end = span.end();
                    // Prefer removing trailing horizontal spaces so `companion object {` -> `companion {`.
                    let mut trailing = end;
                    while trailing < bytes.len() && matches!(bytes[trailing], b' ' | b'\t') {
                        trailing += 1;
                    }
                    if trailing > end {
                        end = trailing;
                    } else {
                        while start > 0 && matches!(bytes[start - 1], b' ' | b'\t') {
                            start -= 1;
                        }
                    }
                    let del_range = Range::new(
                        utf16_position(sources, source_id, start)?,
                        utf16_position(sources, source_id, end)?,
                    );
                    let edit = super::build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(del_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Remove legacy 'object' keyword".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            UNSUPPORTED_PARAMETER_DEFAULT_CODE => {
                let span = diag.primary_span();
                if span.end() <= text.len() && text[span.start()..span.end()].starts_with('=') {
                    let bytes = text.as_bytes();
                    let mut start = span.start();
                    while start > 0 && matches!(bytes[start - 1], b' ' | b'\t') {
                        start -= 1;
                    }
                    let del_range = Range::new(
                        utf16_position(sources, source_id, start)?,
                        utf16_position(sources, source_id, span.end())?,
                    );
                    let edit = super::build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(del_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Remove unsupported parameter default".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            DUPLICATE_ARGUMENT_MODE_CODE | DUPLICATE_PARAMETER_MODE_CODE => {
                let span = diag.primary_span();
                if span.end() <= text.len()
                    && matches!(
                        &text[span.start()..span.end()],
                        "own" | "borrow" | "inout" | "&"
                    )
                {
                    let bytes = text.as_bytes();
                    let mut start = span.start();
                    let mut end = span.end();
                    let mut trailing = end;
                    while trailing < bytes.len() && matches!(bytes[trailing], b' ' | b'\t') {
                        trailing += 1;
                    }
                    if trailing > end {
                        end = trailing;
                    } else {
                        while start > 0 && matches!(bytes[start - 1], b' ' | b'\t') {
                            start -= 1;
                        }
                    }
                    let del_range = Range::new(
                        utf16_position(sources, source_id, start)?,
                        utf16_position(sources, source_id, end)?,
                    );
                    let edit = super::build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(del_range, String::new()),
                        supports_document_changes,
                    );
                    let title = if code == DUPLICATE_ARGUMENT_MODE_CODE {
                        "Remove duplicate argument mode"
                    } else {
                        "Remove duplicate parameter mode"
                    };
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: title.to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            MISPLACED_PACKAGE_DIRECTIVE_CODE | MISPLACED_IMPORT_DIRECTIVE_CODE => {
                let Some(parsed) = parsed else {
                    continue;
                };
                let diag_span = diag.primary_span();
                let Some(dir_span) = parsed.roots().iter().find_map(|&root_id| {
                    let node = parsed.ast().items().get(root_id).ok()?;
                    (matches!(node.payload(), Item::Error)
                        && node.span().source_id() == source_id
                        && node.span().start() == diag_span.start()
                        && node.span().end() <= text.len())
                    .then_some(node.span())
                }) else {
                    continue;
                };
                let directive_text = text[dir_span.start()..dir_span.end()].trim();
                if directive_text.is_empty() {
                    continue;
                }
                let del_range = line_delete_range(sources, source_id, text, dir_span)?;
                let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };

                if code == MISPLACED_PACKAGE_DIRECTIVE_CODE {
                    let (title, edits) = if parsed.package().is_some() {
                        (
                            "Remove duplicate 'package' directive",
                            vec![TextEdit::new(del_range, String::new())],
                        )
                    } else {
                        let top = lsp_types::Position::new(0, 0);
                        (
                            "Move 'package' directive to top of file",
                            vec![
                                TextEdit::new(
                                    Range::new(top, top),
                                    format!("{directive_text}{nl}{nl}"),
                                ),
                                TextEdit::new(del_range, String::new()),
                            ],
                        )
                    };
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: title.to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(super::build_single_file_edits(
                            uri,
                            doc_version,
                            edits,
                            supports_document_changes,
                        )),
                        ..CodeAction::default()
                    }));
                } else {
                    let (insert_pos, insert_prefix, insert_suffix) =
                        super::import_insertion_point(sources, source_id, Some(parsed), text)?;
                    let edits = vec![
                        TextEdit::new(
                            Range::new(insert_pos, insert_pos),
                            format!("{insert_prefix}{directive_text}{insert_suffix}"),
                        ),
                        TextEdit::new(del_range, String::new()),
                    ];
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Move 'import' directive to file header".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(super::build_single_file_edits(
                            uri,
                            doc_version,
                            edits,
                            supports_document_changes,
                        )),
                        ..CodeAction::default()
                    }));
                }
            }
            INVALID_ARGUMENT_MODE_ORDERING_CODE => {
                let Some(parsed) = parsed else {
                    continue;
                };
                let eq_span = diag.primary_span();
                let matched = parsed.ast().expressions().iter().find_map(|(_, node)| {
                    let Expression::Call { arguments, .. } = node.payload() else {
                        return None;
                    };
                    arguments.iter().find_map(|arg| {
                        let Some(ParameterModeMarker::Inout(amp_span)) = arg.mode_marker else {
                            return None;
                        };
                        let val_span = parsed.ast().expressions().get(arg.value).ok()?.span();
                        (amp_span.source_id() == source_id
                            && amp_span.end() < eq_span.start()
                            && eq_span.end() <= val_span.start()
                            && val_span.end() <= text.len())
                        .then_some((amp_span, val_span))
                    })
                });
                let Some((amp_span, val_span)) = matched else {
                    continue;
                };
                let arg_name = text[amp_span.end()..eq_span.start()].trim();
                let val_text = text[val_span.start()..val_span.end()].trim();
                if !arg_name.is_empty() && !val_text.is_empty() {
                    let replace_range = Range::new(
                        utf16_position(sources, source_id, amp_span.start())?,
                        utf16_position(sources, source_id, val_span.end())?,
                    );
                    let edit = super::build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(replace_range, format!("{arg_name} = &{val_text}")),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: "Move '&' after argument name".to_owned(),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            INVALID_DECLARATION_MODIFIER_CODE => {
                let span = diag.primary_span();
                if diag.message() == "invalid declaration modifier"
                    && span.end() <= text.len()
                    && matches!(
                        &text[span.start()..span.end()],
                        "public" | "private" | "internal" | "override" | "borrow" | "inout" | "own"
                    )
                {
                    let modifier = &text[span.start()..span.end()];
                    let bytes = text.as_bytes();
                    let mut start = span.start();
                    let mut end = span.end();
                    let mut trailing = end;
                    while trailing < bytes.len() && matches!(bytes[trailing], b' ' | b'\t') {
                        trailing += 1;
                    }
                    if trailing > end {
                        end = trailing;
                    } else {
                        while start > 0 && matches!(bytes[start - 1], b' ' | b'\t') {
                            start -= 1;
                        }
                    }
                    let del_range = Range::new(
                        utf16_position(sources, source_id, start)?,
                        utf16_position(sources, source_id, end)?,
                    );
                    let edit = super::build_single_file_edit(
                        uri,
                        doc_version,
                        TextEdit::new(del_range, String::new()),
                        supports_document_changes,
                    );
                    actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                        title: format!("Remove invalid modifier '{modifier}'"),
                        kind: Some(CodeActionKind::QUICKFIX),
                        is_preferred: Some(true),
                        edit: Some(edit),
                        ..CodeAction::default()
                    }));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn line_delete_range(
    sources: &SourceMap,
    source_id: SourceId,
    text: &str,
    span: lang_frontend::source::Span,
) -> Result<Range, PositionMappingError> {
    let bytes = text.as_bytes();
    let line_start = text[..span.start()]
        .rfind(['\n', '\r'])
        .map_or(0, |i| i + 1);
    let only_ws_before = bytes[line_start..span.start()]
        .iter()
        .all(|&b| matches!(b, b' ' | b'\t'));
    let mut after = span.end();
    while after < bytes.len() && matches!(bytes[after], b' ' | b'\t' | b';') {
        after += 1;
    }
    let end_byte = crate::code_actions_kernel::unused_import_delete_end(bytes, after);
    let consumed_line_end = end_byte == bytes.len()
        || (end_byte > span.end() && matches!(bytes[end_byte - 1], b'\n' | b'\r'));
    let start_byte = if only_ws_before && consumed_line_end {
        line_start
    } else {
        span.start()
    };
    Ok(Range::new(
        utf16_position(sources, source_id, start_byte)?,
        utf16_position(sources, source_id, end_byte)?,
    ))
}
