//! 入口和最终产物的只读预检。驱动在获取依赖前使用，编译器仍在自己的进程内核验。

#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::{ffi::OsStr, fs, io, path::Path};

use lang_frontend::{
    lexer::{LexemeKind, TokenKind, lex},
    source::SourceMap,
};

/// 使用 Koven 词法规则解析项目入口，不查询声明。
pub fn parse_selector(selector: &OsStr) -> Result<Vec<String>, String> {
    let selector = selector
        .to_str()
        .ok_or_else(|| "project entry selector must be valid UTF-8".to_owned())?;
    let segments = selector.split('.').collect::<Vec<_>>();
    let all_valid = segments.iter().all(|segment| is_koven_identifier(segment));
    if !lang_cli_kernel::selector_segments_guard::is_valid_selector_shape(segments.len(), all_valid)
    {
        return Err(format!(
            "project entry selector {selector:?} must be dot-separated Koven identifiers"
        ));
    }
    Ok(segments.into_iter().map(str::to_owned).collect())
}

fn is_koven_identifier(segment: &str) -> bool {
    let mut sources = SourceMap::new();
    let Ok(source) = sources.add_source("<project-entry-selector>", segment) else {
        return false;
    };
    let Ok(lexed) = lex(&sources, source) else {
        return false;
    };
    lexed.diagnostics().is_empty()
        && matches!(
            lexed.lexemes(),
            [identifier, eof]
                if identifier.kind() == LexemeKind::Token(TokenKind::Identifier)
                    && eof.kind() == LexemeKind::Eof
        )
}

/// 拒绝任何已占用的最终产物路径，返回编译器应在其中预留临时目录的父目录。
pub fn preflight_output(output: &Path) -> io::Result<&Path> {
    require_absent(output)?;
    #[cfg(target_os = "macos")]
    require_absent(&debug_bundle_path(output))?;
    Ok(output
        .parent()
        .filter(|p| {
            !lang_cli_kernel::parent_dir_fallback::should_fallback_to_dot(p.as_os_str().len())
        })
        .unwrap_or(Path::new(".")))
}

fn require_absent(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("output already exists: {}", path.display()),
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(target_os = "macos")]
/// 预检与发布共用的 macOS 调试包路径。
pub fn debug_bundle_path(output: &Path) -> PathBuf {
    let mut name = output.as_os_str().to_os_string();
    name.push(".dSYM");
    PathBuf::from(name)
}
