//! 补全调用括号片段的上下文抑制判定（独立拆分以保持 `completion.rs` 精简）。

use lang_frontend::source::SourceId;

use crate::unit_analysis_snapshot::UnitAnalysisSnapshot;

/// 在 `import` 语句、`::` 可调用引用或已有 `(` 之前抑制函数调用括号片段，避免插入非法或重复括号。
pub(super) fn should_suppress_call_snippet(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
    offset: usize,
) -> bool {
    let Ok(text) = snapshot.name_snapshot().sources().source_text(source_id) else {
        return false;
    };
    let clamped = offset.min(text.len());
    let bytes = text.as_bytes();

    // 1. Inside an `import` declaration (parsed span or line starting with `import `).
    if let Some(parsed) = snapshot
        .name_snapshot()
        .parsed_files()
        .iter()
        .find(|p| p.source_id() == source_id)
        && parsed
            .imports()
            .iter()
            .any(|imp| imp.span.start() <= clamped && clamped <= imp.span.end())
    {
        return true;
    }
    let line_start = text[..clamped].rfind('\n').map_or(0, |i| i + 1);
    let trimmed_line = text[line_start..clamped].trim_start();
    if trimmed_line.starts_with("import ") || trimmed_line.starts_with("import\t") {
        return true;
    }

    // 2. Immediately followed by `(` after the current identifier token.
    let mut after = clamped;
    while after < bytes.len() && (bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_') {
        after += 1;
    }
    while after < bytes.len() && matches!(bytes[after], b' ' | b'\t') {
        after += 1;
    }
    if bytes.get(after) == Some(&b'(') {
        return true;
    }

    // 3. Callable reference (`::member`).
    let mut before = clamped;
    while before > 0 && (bytes[before - 1].is_ascii_alphanumeric() || bytes[before - 1] == b'_') {
        before -= 1;
    }
    while before > 0 && matches!(bytes[before - 1], b' ' | b'\t') {
        before -= 1;
    }
    before >= 2 && &bytes[before - 2..before] == b"::"
}
