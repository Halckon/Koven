//! 编译器自带 Koven 源码资产的加载边界；授权只绑定宿主新建的 SourceId。
use std::collections::BTreeSet;

use crate::unit_build::UnitBuildError;
use lang_frontend::{
    analysis::{DISPLAY_PATH, UnitSourceDescriptor, append_builtin_display},
    name_resolution::{NameEnvironment, SourceUnitInput},
    source::{SourceError, SourceId, SourceMap},
    type_checking::TypeEnvironment,
};

const RANGE_PATH: &str = "koven/algorithms/ranges.ko";
const RANGE_TEXT: &str = include_str!("../../lang-std/koven/algorithms/ranges.ko");
const RESULT_PATH: &str = "koven/core/result.ko";
const RESULT_TEXT: &str = include_str!("../../lang-std/koven/core/result.ko");
const TEXT_PATH: &str = "koven/text/text.ko";
const TEXT_TEXT: &str = include_str!("../../lang-std/koven/text/text.ko");
const IO_PATH: &str = "koven/io/path.ko";
const IO_TEXT: &str = include_str!("../../lang-std/koven/io/path.ko");
const PAIR_PATH: &str = "koven/core/pair.ko";
const PAIR_TEXT: &str = include_str!("../../lang-std/koven/core/pair.ko");
const STDOUT_PATH: &str = "koven/io/stdout.ko";
const STDOUT_TEXT: &str = include_str!("../../lang-std/koven/io/stdout.ko");
const STDERR_PATH: &str = "koven/io/stderr.ko";
const STDERR_TEXT: &str = include_str!("../../lang-std/koven/io/stderr.ko");
const MATH_PATH: &str = "koven/math/math.ko";
const MATH_TEXT: &str = include_str!("../../lang-std/koven/math/math.ko");
const CONCURRENT_PATH: &str = "koven/concurrent/concurrent.ko";
const CONCURRENT_TEXT: &str = include_str!("../../lang-std/koven/concurrent/concurrent.ko");
const FILE_PATH: &str = "koven/io/file.ko";
const FILE_TEXT: &str = include_str!("../../lang-std/koven/io/file.ko");
const NET_PATH: &str = "koven/net/net.ko";
const NET_TEXT: &str = include_str!("../../lang-std/koven/net/net.ko");
const STANDARD_ROOT: &str = "koven-std";

/// 全部标准源码的逻辑路径。
const STANDARD_PATHS: [&str; 12] = [
    RANGE_PATH,
    RESULT_PATH,
    TEXT_PATH,
    DISPLAY_PATH,
    IO_PATH,
    PAIR_PATH,
    STDOUT_PATH,
    STDERR_PATH,
    MATH_PATH,
    CONCURRENT_PATH,
    FILE_PATH,
    NET_PATH,
];

/// 单元中的用户源码，按输入顺序。按身份而非显示名判断：逻辑路径与源码文本都等于某份内嵌
/// 标准源码（`display` 文本由 frontend 生成，按其逻辑路径与 root 下的同组身份判断）的输入是标准
/// 源码。用户文件只有逐字复制标准源码且使用同一逻辑路径时才会被排除；这样的文件与真正的标准
/// 源码声明同一 package 与同名声明，在名称阶段即报错，不会走到所有权对照。
pub(crate) fn user_source_ids(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
) -> Vec<SourceId> {
    let embedded = |input: &SourceUnitInput<'_>| {
        let text = sources.source_text(input.source_id()).ok();
        match input.logical_path() {
            Some(RANGE_PATH) => text == Some(RANGE_TEXT),
            Some(RESULT_PATH) => text == Some(RESULT_TEXT),
            Some(TEXT_PATH) => text == Some(TEXT_TEXT),
            Some(IO_PATH) => text == Some(IO_TEXT),
            Some(PAIR_PATH) => text == Some(PAIR_TEXT),
            Some(STDOUT_PATH) => text == Some(STDOUT_TEXT),
            Some(STDERR_PATH) => text == Some(STDERR_TEXT),
            Some(MATH_PATH) => text == Some(MATH_TEXT),
            Some(CONCURRENT_PATH) => text == Some(CONCURRENT_TEXT),
            Some(FILE_PATH) => text == Some(FILE_TEXT),
            Some(NET_PATH) => text == Some(NET_TEXT),
            _ => false,
        }
    };
    // 标准 root：持有嵌入文本标准源码的 root；display 与它们同 root 追加。
    let standard_root = inputs
        .iter()
        .find(|input| embedded(input))
        .and_then(|input| input.root_identity());
    inputs
        .iter()
        .filter(|input| {
            let display = input.logical_path() == Some(DISPLAY_PATH)
                && standard_root.is_some()
                && input.root_identity() == standard_root;
            !embedded(input) && !display
        })
        .map(|input| input.source_id())
        .collect()
}

// CLI caller 必须为 map 中每份既有 source 登记一个 descriptor；后续 single adapter 也须保持。
// N 份既有 source 最多占用 N 个候选展示名；不把该私有边界推广为任意 SourceMap 的计数 API。
// 依次追加 ranges、result、text、display、io、pair、stdout，既有标准 descriptor 位置保持不变。
pub(crate) fn append_standard_sources(
    sources: &mut SourceMap,
    descriptors: &mut Vec<UnitSourceDescriptor>,
    names: &mut NameEnvironment,
    types: &mut TypeEnvironment,
) -> Result<(), UnitBuildError> {
    let root = available_standard_root(descriptors);
    let range = register(sources, descriptors.len(), RANGE_PATH, RANGE_TEXT)?;
    types
        .authorize_range_source(sources, range)
        .map_err(UnitBuildError::StandardSource)?;
    types
        .authorize_range_extension_source(sources, range)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(&root, RANGE_PATH, range));

    let result = register(sources, descriptors.len(), RESULT_PATH, RESULT_TEXT)?;
    names
        .authorize_builtin_source(sources, result)
        .map_err(UnitBuildError::Source)?;
    descriptors.push(UnitSourceDescriptor::new(&root, RESULT_PATH, result));
    let text = register(sources, descriptors.len(), TEXT_PATH, TEXT_TEXT)?;
    types
        .authorize_text_source(sources, text)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(&root, TEXT_PATH, text));
    append_builtin_display(sources, descriptors, names, &root).map_err(UnitBuildError::Source)?;
    let io = register(sources, descriptors.len(), IO_PATH, IO_TEXT)?;
    names
        .authorize_path_text_source(sources, io)
        .map_err(UnitBuildError::Source)?;
    types
        .authorize_text_source(sources, io)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(&root, IO_PATH, io));
    let pair = register(sources, descriptors.len(), PAIR_PATH, PAIR_TEXT)?;
    names
        .authorize_pair_source(sources, pair)
        .map_err(UnitBuildError::Source)?;
    descriptors.push(UnitSourceDescriptor::new(&root, PAIR_PATH, pair));
    let stdout = register(sources, descriptors.len(), STDOUT_PATH, STDOUT_TEXT)?;
    names
        .authorize_stdout_source(sources, stdout)
        .map_err(UnitBuildError::Source)?;
    types
        .authorize_stdout_source(sources, stdout)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(&root, STDOUT_PATH, stdout));
    let stderr = register(sources, descriptors.len(), STDERR_PATH, STDERR_TEXT)?;
    names
        .authorize_stderr_source(sources, stderr)
        .map_err(UnitBuildError::Source)?;
    types
        .authorize_stderr_source(sources, stderr)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(&root, STDERR_PATH, stderr));
    let math = register(sources, descriptors.len(), MATH_PATH, MATH_TEXT)?;
    types
        .authorize_math_source(sources, math)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(&root, MATH_PATH, math));
    // SPEC-0915：koven.concurrent 追加在末尾，既有标准 descriptor 位置不变。
    let concurrent = register(sources, descriptors.len(), CONCURRENT_PATH, CONCURRENT_TEXT)?;
    names
        .authorize_concurrent_source(sources, concurrent)
        .map_err(UnitBuildError::Source)?;
    types
        .authorize_concurrent_source(sources, concurrent)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(
        &root,
        CONCURRENT_PATH,
        concurrent,
    ));
    // SPEC-0926：koven.io.File 追加在末尾；同时授权文本原语以复用 UTF-8 检验与复制。
    let file = register(sources, descriptors.len(), FILE_PATH, FILE_TEXT)?;
    types
        .authorize_text_source(sources, file)
        .map_err(UnitBuildError::StandardSource)?;
    types
        .authorize_file_source(sources, file)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(&root, FILE_PATH, file));
    // SPEC-0927：koven.net 追加在末尾，既有标准 descriptor 位置不变；token 类型与 socket 原语
    // 只在该实际源内可解析、可调用。
    let net = register(sources, descriptors.len(), NET_PATH, NET_TEXT)?;
    names
        .authorize_net_source(sources, net)
        .map_err(UnitBuildError::Source)?;
    types
        .authorize_net_source(sources, net)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(&root, NET_PATH, net));
    Ok(())
}

// 用户 root/path 不变；只避让实际重合的完整键，标准源共享同一宿主 root。
fn available_standard_root(descriptors: &[UnitSourceDescriptor]) -> String {
    let occupied = descriptors
        .iter()
        .filter(|source| {
            source
                .logical_path()
                .is_some_and(|path| STANDARD_PATHS.contains(&path))
        })
        .filter_map(UnitSourceDescriptor::root_identity)
        .collect::<BTreeSet<_>>();
    let mut root = STANDARD_ROOT.to_owned();
    // N 个占用 root 至多阻挡 N 个候选；原 root 加 N 个后缀必有空闲项。
    let max_candidates =
        lang_cli_kernel::standard_root::standard_root_candidate_count(occupied.len());
    for suffix in 1..max_candidates {
        if !occupied.contains(root.as_str()) {
            break;
        }
        root = format!("{STANDARD_ROOT}-{suffix}");
    }
    root
}

fn register(
    sources: &mut SourceMap,
    existing: usize,
    path: &str,
    text: &'static str,
) -> Result<SourceId, UnitBuildError> {
    let display_name = format!("{STANDARD_ROOT}/{path}");
    let mut registered = sources.add_source(&display_name, text);
    let max_attempts =
        lang_cli_kernel::standard_register_retry::standard_register_max_attempts(existing);
    for suffix in 1..max_attempts {
        let is_dup = matches!(&registered, Err(SourceError::DuplicateSourceName { .. }));
        if !lang_cli_kernel::standard_register_retry::should_retry_standard_register(
            is_dup, suffix, existing,
        ) {
            break;
        }
        registered = sources.add_source(format!("{display_name} [standard source {suffix}]"), text);
    }
    // 若私有 caller 没有完整登记 descriptor，保留最后真实错误，不无界尝试或伪造成功。
    registered.map_err(UnitBuildError::Source)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod source_identity_tests;
