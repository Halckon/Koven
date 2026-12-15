//! SPEC-0392 §923: `workspace/symbol` 智能匹配与相关性排序（精确 > 前缀 > CamelCase/snake_case 首字母缩写 > 子串，支持限定路径查询）。

/// 计算 `workspace/symbol` 候选符号与查询串的匹配相关度（数值越小越靠前；不匹配返回 `None`）。
pub(super) fn match_workspace_symbol(
    name: &str,
    container: Option<&str>,
    query: &str,
) -> Option<u8> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Some(0);
    }

    if trimmed.contains('.') {
        let query_parts: Vec<&str> = trimmed.split('.').collect();
        if query_parts.iter().any(|part| part.is_empty()) {
            return None;
        }
        let (&name_query, container_queries) = query_parts.split_last()?;
        let name_rank = match_segment(name, name_query)?;
        let container_str = container?;
        let container_parts: Vec<&str> = container_str.split('.').collect();
        if container_parts.len() < container_queries.len() {
            return None;
        }
        let offset = container_parts.len() - container_queries.len();
        let mut worst_container_rank = 0_u8;
        for (c_seg, q_seg) in container_parts[offset..]
            .iter()
            .zip(container_queries.iter())
        {
            let seg_rank = match_segment(c_seg, q_seg)?;
            worst_container_rank = worst_container_rank.max(seg_rank);
        }
        return Some(
            name_rank
                .saturating_mul(4)
                .saturating_add(worst_container_rank),
        );
    }

    match_segment(name, trimmed)
}

fn match_segment(candidate: &str, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let cand_lower = candidate.to_ascii_lowercase();
    let q_lower = query.to_ascii_lowercase();
    if cand_lower == q_lower {
        return Some(0);
    }
    if cand_lower.starts_with(&q_lower) {
        return Some(1);
    }
    if matches_word_initials(candidate, query) {
        return Some(2);
    }
    if cand_lower.contains(&q_lower) {
        return Some(3);
    }
    None
}

/// 判断 `query` 是否命中 `candidate` 的 CamelCase / snake_case 词首边界（至少跨 2 个词首）。
fn matches_word_initials(candidate: &str, query: &str) -> bool {
    let c_bytes = candidate.as_bytes();
    let q_bytes = query.as_bytes();
    if q_bytes.len() < 2 || c_bytes.is_empty() || q_bytes.len() > c_bytes.len() {
        return false;
    }

    let word_starts = collect_word_starts(c_bytes);
    if word_starts.len() < 2 {
        return false;
    }

    let first_start = word_starts[0];
    if !c_bytes[first_start].eq_ignore_ascii_case(&q_bytes[0]) {
        return false;
    }

    match_from_word(c_bytes, q_bytes, &word_starts, 1, first_start + 1, 0, 1)
}

fn collect_word_starts(bytes: &[u8]) -> Vec<usize> {
    let mut starts = Vec::new();
    for i in 0..bytes.len() {
        let b = bytes[i];
        if !b.is_ascii_alphanumeric() {
            continue;
        }
        let is_start = if starts.is_empty() {
            true
        } else {
            let prev = bytes[i - 1];
            let after_sep = !prev.is_ascii_alphanumeric();
            let camel_rise =
                b.is_ascii_uppercase() && (prev.is_ascii_lowercase() || prev.is_ascii_digit());
            let acronym_end = b.is_ascii_uppercase()
                && prev.is_ascii_uppercase()
                && i + 1 < bytes.len()
                && bytes[i + 1].is_ascii_lowercase();
            after_sep || camel_rise || acronym_end
        };
        if is_start {
            starts.push(i);
        }
    }
    starts
}

fn match_from_word(
    c_bytes: &[u8],
    q_bytes: &[u8],
    word_starts: &[usize],
    q_idx: usize,
    next_cont_pos: usize,
    cur_word_idx: usize,
    words_hit: usize,
) -> bool {
    if q_idx == q_bytes.len() {
        return words_hit >= 2;
    }
    let q_ch = q_bytes[q_idx];

    // 1. Prefer jumping to a later word start (CamelCase / snake_case initial).
    for (w_idx, &w_pos) in word_starts.iter().enumerate().skip(cur_word_idx + 1) {
        if c_bytes[w_pos].eq_ignore_ascii_case(&q_ch)
            && match_from_word(
                c_bytes,
                q_bytes,
                word_starts,
                q_idx + 1,
                w_pos + 1,
                w_idx,
                words_hit + 1,
            )
        {
            return true;
        }
    }

    // 2. Otherwise allow continuing the current word when query char is not an uppercase jump.
    if next_cont_pos < c_bytes.len()
        && (!q_ch.is_ascii_uppercase() || c_bytes[next_cont_pos].is_ascii_uppercase())
        && c_bytes[next_cont_pos].eq_ignore_ascii_case(&q_ch)
    {
        return match_from_word(
            c_bytes,
            q_bytes,
            word_starts,
            q_idx + 1,
            next_cont_pos + 1,
            cur_word_idx,
            words_hit,
        );
    }

    false
}
