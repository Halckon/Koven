//! 补全调用括号片段的上下文抑制判定（独立拆分以保持 `completion.rs` 精简）。

use lang_frontend::source::SourceId;

use crate::unit_analysis_snapshot::UnitAnalysisSnapshot;

/// 判断光标是否位于 `import` 声明内（已解析 `import` 范围或以 `import ` 开头的行）。
pub(super) fn is_inside_import_statement(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
    offset: usize,
) -> bool {
    let Ok(text) = snapshot.name_snapshot().sources().source_text(source_id) else {
        return false;
    };
    let clamped = offset.min(text.len());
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
    trimmed_line.starts_with("import ") || trimmed_line.starts_with("import\t")
}

/// 在 `import` 语句、`::` 可调用引用或已有 `(` / `<...>(` 之前抑制函数调用括号片段，避免插入非法或重复括号。
pub(super) fn should_suppress_call_snippet(
    snapshot: &UnitAnalysisSnapshot,
    source_id: SourceId,
    offset: usize,
) -> bool {
    // 1. Inside an `import` declaration (parsed span or line starting with `import `).
    if is_inside_import_statement(snapshot, source_id, offset) {
        return true;
    }
    let Ok(text) = snapshot.name_snapshot().sources().source_text(source_id) else {
        return false;
    };
    let clamped = offset.min(text.len());
    let bytes = text.as_bytes();

    // 2. Immediately followed by `(` or explicit generic type arguments `<...>(` after the current identifier token.
    let mut after = clamped;
    while after < bytes.len() && (bytes[after].is_ascii_alphanumeric() || bytes[after] == b'_') {
        after += 1;
    }
    while after < bytes.len() && matches!(bytes[after], b' ' | b'\t') {
        after += 1;
    }
    if bytes.get(after) == Some(&b'(') || followed_by_generic_call_args(bytes, after) {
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

fn followed_by_generic_call_args(bytes: &[u8], start: usize) -> bool {
    if bytes.get(start) != Some(&b'<') {
        return false;
    }
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'<' => depth += 1,
            b'>' => {
                // Skip `->` inside function type arguments (e.g. `<(Int) -> Int>(`).
                if i > start && bytes[i - 1] == b'-' {
                    i += 1;
                    continue;
                }
                depth -= 1;
                if depth == 0 {
                    let mut after_gt = i + 1;
                    while after_gt < bytes.len() && matches!(bytes[after_gt], b' ' | b'\t') {
                        after_gt += 1;
                    }
                    return bytes.get(after_gt) == Some(&b'(');
                }
            }
            b'\n' | b'\r' | b';' | b'{' | b'}' | b'=' => return false,
            _ => {}
        }
        i += 1;
    }
    false
}
