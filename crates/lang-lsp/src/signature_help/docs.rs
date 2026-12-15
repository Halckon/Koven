//! SPEC-0392 §916: `textDocument/signatureHelp` 文档注释与 `@param` 标签解析透传。

use std::collections::BTreeMap;

use lang_frontend::{parser::ParsedFile, source::SourceMap};

use super::format::SignatureEntry;
use crate::ide_features::doc_comments;

/// 将前置 `///` / `/** ... */` 文档注释与 `@param` 说明写入 `SignatureEntry`。
pub(super) fn attach_signature_docs(
    entries: &mut [SignatureEntry],
    sources: &SourceMap,
    parsed_files: &[ParsedFile],
) {
    for entry in entries {
        let Some(target_span) = entry.doc_target else {
            continue;
        };
        let Some(raw_doc) = doc_comments::doc_for_name_span(sources, parsed_files, target_span)
        else {
            continue;
        };
        let (summary, param_docs) = parse_doc_and_params(&raw_doc);
        if let Some(summary_text) = summary {
            entry.info.documentation = Some(doc_comments::markdown_documentation(summary_text));
        }
        if let Some(params) = entry.info.parameters.as_mut() {
            for (param_name, param_info) in entry.param_names.iter().zip(params.iter_mut()) {
                if let Some(desc) = param_docs.get(param_name) {
                    param_info.documentation =
                        Some(doc_comments::markdown_documentation(desc.clone()));
                }
            }
        }
    }
}

/// 分离文档摘要与 `@param <name> <desc>` 参数说明（支持多行续接与可选 `-`/`:` 分隔符）。
fn parse_doc_and_params(raw_doc: &str) -> (Option<String>, BTreeMap<String, String>) {
    let mut summary_lines: Vec<&str> = Vec::new();
    let mut param_docs: BTreeMap<String, String> = BTreeMap::new();
    let mut active_param: Option<String> = None;

    for line in raw_doc.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("@param")
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            let rest = rest.trim_start();
            let mut parts = rest.splitn(2, char::is_whitespace);
            if let Some(name) = parts.next().filter(|s| !s.is_empty()) {
                let desc = parts
                    .next()
                    .unwrap_or("")
                    .trim_start()
                    .trim_start_matches(['-', ':'])
                    .trim();
                active_param = Some(name.to_owned());
                if !desc.is_empty() {
                    param_docs.insert(name.to_owned(), desc.to_owned());
                } else {
                    param_docs.entry(name.to_owned()).or_default();
                }
                continue;
            }
        }

        if let Some(current_name) = active_param.as_deref() {
            if trimmed.is_empty() || trimmed.starts_with('@') {
                active_param = None;
                if trimmed.starts_with('@') {
                    summary_lines.push(line);
                }
            } else {
                let entry = param_docs.entry(current_name.to_owned()).or_default();
                if !entry.is_empty() {
                    entry.push(' ');
                }
                entry.push_str(trimmed);
            }
            continue;
        }

        summary_lines.push(line);
    }

    param_docs.retain(|_, v| !v.trim().is_empty());

    while summary_lines.first().is_some_and(|l| l.trim().is_empty()) {
        summary_lines.remove(0);
    }
    while summary_lines.last().is_some_and(|l| l.trim().is_empty()) {
        summary_lines.pop();
    }
    let summary = (!summary_lines.is_empty()).then(|| summary_lines.join("\n"));
    (summary, param_docs)
}
