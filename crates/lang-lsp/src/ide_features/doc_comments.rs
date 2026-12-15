//! 声明前导文档注释提取（支持 `///` 行文档注释与 `/** ... */` KDoc 块文档注释）。

use lang_frontend::{
    name_resolution::UnitDeclaration,
    parser::{Item, NameMarker, ParsedFile},
    source::{SourceMap, Span},
};
use lsp_types::{Documentation, MarkupContent, MarkupKind};

/// 提取紧邻 `decl_start` 之前的文档注释（支持 `///` 与 `/** ... */`），忽略普通 `//`、`/* ... */` 及空行隔离注释。
pub(crate) fn extract_leading_doc_comment(text: &str, decl_start: usize) -> Option<String> {
    let clamped = decl_start.min(text.len());
    let line_start = text[..clamped].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[..line_start];
    let lines: Vec<&str> = before.lines().collect();
    let last_line = lines.last()?.trim();

    if last_line.starts_with("///") {
        let mut doc_lines = Vec::new();
        for raw in lines.iter().rev() {
            let trimmed = raw.trim();
            if let Some(rest) = trimmed.strip_prefix("///") {
                doc_lines.push(strip_single_leading_space(rest).to_owned());
            } else {
                break;
            }
        }
        if doc_lines.is_empty() {
            return None;
        }
        doc_lines.reverse();
        return trim_empty_edge_lines(&doc_lines);
    }

    if last_line.ends_with("*/") {
        return extract_block_kdoc(&lines);
    }

    None
}

/// 查找顶层声明对应的前导文档注释。
pub(crate) fn doc_for_declaration(
    sources: &SourceMap,
    parsed_files: &[ParsedFile],
    decl: &UnitDeclaration,
) -> Option<String> {
    let source_id = decl.name_span().source_id();
    let text = sources.source_text(source_id).ok()?;
    let ast_start = parsed_files
        .iter()
        .find(|p| p.source_id() == source_id)
        .and_then(|p| p.ast().items().get(decl.root()).ok())
        .map_or(decl.name_span().start(), |item| item.span().start());
    extract_leading_doc_comment(text, ast_start)
}

/// 查找成员/局部声明名称范围对应的前导文档注释（自动回溯到含修饰符的声明起点）。
pub(crate) fn doc_for_name_span(
    sources: &SourceMap,
    parsed_files: &[ParsedFile],
    name_span: Span,
) -> Option<String> {
    let text = sources.source_text(name_span.source_id()).ok()?;
    let decl_start = parsed_files
        .iter()
        .find(|p| p.source_id() == name_span.source_id())
        .and_then(|parsed| find_enclosing_member_item_start(parsed, name_span))
        .unwrap_or_else(|| name_span.start());
    extract_leading_doc_comment(text, decl_start)
}

/// 将提取的文档文本包装为 LSP Markdown `Documentation`。
pub(crate) fn markdown_documentation(doc: String) -> Documentation {
    Documentation::MarkupContent(MarkupContent {
        kind: MarkupKind::Markdown,
        value: doc,
    })
}

fn find_enclosing_member_item_start(parsed: &ParsedFile, name_span: Span) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (_, node) in parsed.ast().items().iter() {
        let matches = match node.payload() {
            Item::Function {
                name: NameMarker::Present(s),
                ..
            }
            | Item::Variable {
                name: NameMarker::Present(s),
                ..
            }
            | Item::Constant {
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
                        Item::Function { name: NameMarker::Present(s), .. }
                        | Item::Variable { name: NameMarker::Present(s), .. }
                        | Item::Constant { name: NameMarker::Present(s), .. }
                        if *s == name_span
                    )
                }),
            _ => false,
        };
        if matches {
            let span = node.span();
            if best.is_none_or(|b| span.len() > b.1) {
                best = Some((span.start(), span.len()));
            }
        }
    }
    best.map(|(start, _)| start)
}

fn extract_block_kdoc(lines: &[&str]) -> Option<String> {
    let last_idx = lines.len().checked_sub(1)?;
    let last_trimmed = lines[last_idx].trim();
    if !last_trimmed.ends_with("*/") {
        return None;
    }

    // Single-line `/** ... */`
    if let Some(open_pos) = last_trimmed.find("/*") {
        if open_pos != 0 {
            return None;
        }
        if !last_trimmed.starts_with("/**") || last_trimmed == "/**/" {
            return None;
        }
        let inner = last_trimmed.strip_prefix("/**")?.strip_suffix("*/")?;
        if inner.contains("*/") {
            return None;
        }
        let cleaned = inner.trim();
        return (!cleaned.is_empty()).then(|| cleaned.to_owned());
    }

    // Multi-line block comment: walk backwards to find the opening `/*`.
    let mut start_idx = None;
    for idx in (0..last_idx).rev() {
        let trimmed = lines[idx].trim();
        if trimmed.contains("*/") {
            return None;
        }
        if let Some(open_pos) = trimmed.find("/*") {
            if open_pos != 0 {
                return None;
            }
            if !trimmed.starts_with("/**") {
                return None;
            }
            start_idx = Some(idx);
            break;
        }
    }
    let start_idx = start_idx?;

    let mut body_lines = Vec::new();
    for (offset, raw) in lines[start_idx..=last_idx].iter().enumerate() {
        let trimmed = raw.trim();
        let is_first = offset == 0;
        let is_last = start_idx + offset == last_idx;
        let mut piece = trimmed;
        if is_first {
            piece = piece.strip_prefix("/**")?;
            piece = piece.trim_start_matches('*');
        }
        if is_last {
            piece = piece.strip_suffix("*/")?;
            piece = piece.trim_end_matches('*');
        }
        if !is_first {
            if let Some(after_star) = piece.strip_prefix('*') {
                piece = strip_single_leading_space(after_star);
            }
        } else {
            piece = piece.trim();
        }
        body_lines.push(piece.trim_end().to_owned());
    }
    trim_empty_edge_lines(&body_lines)
}

fn strip_single_leading_space(s: &str) -> &str {
    s.strip_prefix(' ')
        .or_else(|| s.strip_prefix('\t'))
        .unwrap_or(s)
}

fn trim_empty_edge_lines(lines: &[String]) -> Option<String> {
    let first = lines.iter().position(|l| !l.trim().is_empty())?;
    let last = lines.iter().rposition(|l| !l.trim().is_empty())?;
    Some(lines[first..=last].join("\n"))
}
