//! 借用绑定预检按源码标识查找已解析文件。
use lang_frontend::parser::ParsedFile;

pub(super) fn binding_parsed_sources<'a>(
    parsed: &[&'a ParsedFile],
) -> std::collections::HashMap<lang_frontend::source::SourceId, &'a ParsedFile> {
    let mut by_source = std::collections::HashMap::with_capacity(parsed.len());
    for &file in parsed {
        #[cfg(test)]
        super::parsed_source_work::visit(1);
        // Preserve the previous first-match walk, including duplicate IDs.
        by_source.entry(file.source_id()).or_insert(file);
    }
    by_source
}
