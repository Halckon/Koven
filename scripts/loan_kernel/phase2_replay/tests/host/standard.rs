//! 带标准库的编译单元：按 `lang-cli` `standard_sources::append_standard_sources` 的次序追加并授权
//! 编译器自带的标准源码（宿主不依赖 `lang-cli`，此处复刻其装配；清单由测试与仓库源码对齐）。
//! 用户文件按 CLI 单文件入口登记为 `single` 根下的“包路径/文件名”（不检查包路径与目录是否一致）；
//! 文件内容与某份标准源码（含 display）相同时，单元只含标准源码，被分析的就是那一份。
// 只有语料统计与 `general_standard` 测试使用；其余挂载 `host` 的测试二进制不引用。
#![allow(dead_code)]
use super::message;
use lang_frontend::{
    analysis::{
        UnitNameSnapshot, UnitSourceDescriptor, analyze_unit_names, append_builtin_display,
    },
    lexer::lex,
    name_resolution::NameEnvironment,
    parser::parse_file,
    source::{SourceId, SourceMap},
    type_checking::{TypeEnvironment, standard_environments},
};

const ROOT: &str = "koven-std";

/// CLI 追加的标准源码（`display` 由前端 `append_builtin_display` 在 text 之后追加）。
pub(crate) const SOURCES: [(&str, &str); 19] = [
    (
        "koven/algorithms/ranges.ko",
        include_str!("../../../../../crates/lang-std/koven/algorithms/ranges.ko"),
    ),
    (
        "koven/core/result.ko",
        include_str!("../../../../../crates/lang-std/koven/core/result.ko"),
    ),
    (
        "koven/text/text.ko",
        include_str!("../../../../../crates/lang-std/koven/text/text.ko"),
    ),
    (
        "koven/io/path.ko",
        include_str!("../../../../../crates/lang-std/koven/io/path.ko"),
    ),
    (
        "koven/core/pair.ko",
        include_str!("../../../../../crates/lang-std/koven/core/pair.ko"),
    ),
    (
        "koven/io/stdout.ko",
        include_str!("../../../../../crates/lang-std/koven/io/stdout.ko"),
    ),
    (
        "koven/io/stderr.ko",
        include_str!("../../../../../crates/lang-std/koven/io/stderr.ko"),
    ),
    (
        "koven/math/math.ko",
        include_str!("../../../../../crates/lang-std/koven/math/math.ko"),
    ),
    (
        "koven/concurrent/concurrent.ko",
        include_str!("../../../../../crates/lang-std/koven/concurrent/concurrent.ko"),
    ),
    (
        "koven/io/file.ko",
        include_str!("../../../../../crates/lang-std/koven/io/file.ko"),
    ),
    (
        "koven/net/net.ko",
        include_str!("../../../../../crates/lang-std/koven/net/net.ko"),
    ),
    (
        "koven/system/system.ko",
        include_str!("../../../../../crates/lang-std/koven/system/system.ko"),
    ),
    (
        "koven/algorithms/transforms.ko",
        include_str!("../../../../../crates/lang-std/koven/algorithms/transforms.ko"),
    ),
    (
        "koven/algorithms/iteration.ko",
        include_str!("../../../../../crates/lang-std/koven/algorithms/iteration.ko"),
    ),
    (
        "koven/time/time.ko",
        include_str!("../../../../../crates/lang-std/koven/time/time.ko"),
    ),
    (
        "koven/builtin/members.ko",
        include_str!("../../../../../crates/lang-std/koven/builtin/members.ko"),
    ),
    (
        "koven/math/big.ko",
        include_str!("../../../../../crates/lang-std/koven/math/big.ko"),
    ),
    (
        "koven/system/environment.ko",
        include_str!("../../../../../crates/lang-std/koven/system/environment.ko"),
    ),
    (
        "koven/collections/collections.ko",
        include_str!("../../../../../crates/lang-std/koven/collections/collections.ko"),
    ),
];

/// 由前端 `append_builtin_display` 在 text 之后追加的 display 源码（与前端嵌入的是同一文件）。
pub(crate) const DISPLAY: &str =
    include_str!("../../../../../crates/lang-std/koven/core/display.ko");

/// 名称快照、与之配套的类型环境，以及被分析文件的源码身份。
pub(crate) struct StandardUnit {
    pub(crate) snapshot: UnitNameSnapshot,
    pub(crate) types: TypeEnvironment,
    pub(crate) user: SourceId,
    /// 标准源码的实际登记次序（逻辑路径）；快照中的描述符已按路径排序，不再保留次序。
    pub(crate) standard_order: Vec<String>,
}

/// 用户文件加标准源码的名称快照；`file_name` 只用于逻辑路径的文件名部分。
pub(crate) fn standard_unit(source: &str, file_name: &str) -> Result<StandardUnit, String> {
    build(source, file_name, SOURCES[0].1)
}

/// 以 `ranges` 取代 `koven/algorithms/ranges.ko` 并分析它本身：受信的范围源码才能声明 carrier
/// 生产者（用户源码报 L0164），测试据此构造标准库中没有的 carrier 函数体。
pub(crate) fn replacing_ranges(ranges: &str) -> Result<StandardUnit, String> {
    build(ranges, "ranges.ko", ranges)
}

fn build(source: &str, file_name: &str, ranges: &str) -> Result<StandardUnit, String> {
    let texts = SOURCES.map(|(path, text)| {
        let text = if path == SOURCES[0].0 { ranges } else { text };
        (path, text)
    });
    let mut sources = SourceMap::new();
    let mut descriptors = Vec::new();
    let own = texts.iter().position(|(_, text)| *text == source);
    let display = source == DISPLAY;
    let mut user = None;
    if own.is_none() && !display {
        let id = sources
            .add_source(format!("single/{file_name}"), source)
            .map_err(message)?;
        let logical = logical_path(&sources, id, file_name)?;
        descriptors.push(UnitSourceDescriptor::new("single", logical, id));
        user = Some(id);
    }
    let (mut names, mut types) = standard_environments();
    for (index, (path, text)) in texts.iter().enumerate() {
        let id = sources
            .add_source(format!("{ROOT}/{path}"), *text)
            .map_err(message)?;
        authorize(&sources, id, path, &mut names, &mut types)?;
        descriptors.push(UnitSourceDescriptor::new(ROOT, *path, id));
        if own == Some(index) {
            user = Some(id);
        }
        if *path == "koven/text/text.ko" {
            append_builtin_display(&mut sources, &mut descriptors, &mut names, ROOT)
                .map_err(message)?;
            if display {
                user = descriptors.last().map(UnitSourceDescriptor::source_id);
            }
        }
    }
    let standard_order = descriptors
        .iter()
        .filter(|descriptor| descriptor.root_identity() == Some(ROOT))
        .filter_map(|descriptor| descriptor.logical_path().map(str::to_owned))
        .collect();
    let snapshot = analyze_unit_names(sources, descriptors, names).map_err(message)?;
    Ok(StandardUnit {
        snapshot,
        types,
        user: user.ok_or("missing analyzed source")?,
        standard_order,
    })
}

/// 与 CLI 相同的授权：每份标准源码只取得自己那一类编译器绑定身份。
fn authorize(
    sources: &SourceMap,
    id: SourceId,
    path: &str,
    names: &mut NameEnvironment,
    types: &mut TypeEnvironment,
) -> Result<(), String> {
    match path {
        "koven/algorithms/ranges.ko" => {
            types.authorize_range_source(sources, id).map_err(message)?;
            types
                .authorize_range_extension_source(sources, id)
                .map_err(message)
        }
        "koven/core/result.ko" => names.authorize_builtin_source(sources, id).map_err(message),
        "koven/text/text.ko" => types.authorize_text_source(sources, id).map_err(message),
        "koven/io/path.ko" => {
            names
                .authorize_path_text_source(sources, id)
                .map_err(message)?;
            types.authorize_text_source(sources, id).map_err(message)
        }
        "koven/core/pair.ko" => names.authorize_pair_source(sources, id).map_err(message),
        "koven/io/stdout.ko" => {
            names
                .authorize_stdout_source(sources, id)
                .map_err(message)?;
            types.authorize_stdout_source(sources, id).map_err(message)
        }
        "koven/io/stderr.ko" => {
            names
                .authorize_stderr_source(sources, id)
                .map_err(message)?;
            types.authorize_stderr_source(sources, id).map_err(message)
        }
        // SPEC-0974：与 CLI 一致，math 源另取可信扩展身份以声明 `pow`。
        "koven/math/math.ko" => {
            types.authorize_math_source(sources, id).map_err(message)?;
            types
                .authorize_range_extension_source(sources, id)
                .map_err(message)
        }
        "koven/concurrent/concurrent.ko" => {
            names
                .authorize_concurrent_source(sources, id)
                .map_err(message)?;
            types
                .authorize_concurrent_source(sources, id)
                .map_err(message)
        }
        // SPEC-0926：与 CLI 一致，file 源同时获文本原语授权；SPEC-1593：并独占 `FileHandle`。
        "koven/io/file.ko" => {
            types.authorize_text_source(sources, id).map_err(message)?;
            names
                .authorize_file_handle_source(sources, id)
                .map_err(message)?;
            types.authorize_file_source(sources, id).map_err(message)
        }
        // SPEC-0927：与 CLI 一致，net 源独占 NetHandle 与 socket 原语；
        // SPEC-1032：与 CLI 一致，net 源另取文本原语（主机名校验按字节读取 String）。
        "koven/net/net.ko" => {
            names.authorize_net_source(sources, id).map_err(message)?;
            types.authorize_net_source(sources, id).map_err(message)?;
            types.authorize_text_source(sources, id).map_err(message)
        }
        // SPEC-0969：与 CLI 一致，system 源独占进程退出原语。
        "koven/system/system.ko" => types.authorize_system_source(sources, id).map_err(message),
        // SPEC-0980 / SPEC-0972：与 CLI 一致，只授予范围扩展身份（可信扩展来源）。
        "koven/algorithms/transforms.ko" | "koven/algorithms/iteration.ko" => types
            .authorize_range_extension_source(sources, id)
            .map_err(message),
        // L6b：与 CLI 一致，time 源授予时间原语与可信扩展身份。
        "koven/time/time.ko" => {
            types.authorize_time_source(sources, id).map_err(message)?;
            types
                .authorize_range_extension_source(sources, id)
                .map_err(message)
        }
        // SPEC-1326：与 CLI 一致，内建成员源只取文本原语授权。
        "koven/builtin/members.ko" => types.authorize_text_source(sources, id).map_err(message),
        // SPEC-1590：与 CLI 一致，big 源只取构造身份。
        "koven/math/big.ko" => types
            .authorize_big_number_source(sources, id)
            .map_err(message),
        // SPEC-1594：与 CLI 一致，environment 源取文本原语与环境变量原语授权。
        "koven/system/environment.ko" => {
            types.authorize_text_source(sources, id).map_err(message)?;
            types
                .authorize_environment_source(sources, id)
                .map_err(message)
        }
        // 与 CLI 一致，纯 Koven collections 源不取得任何编译器绑定授权。
        "koven/collections/collections.ko" => Ok(()),
        other => Err(format!("unknown standard source {other}")),
    }
}

/// CLI 单文件入口的逻辑路径：包段加文件名。
fn logical_path(sources: &SourceMap, id: SourceId, file_name: &str) -> Result<String, String> {
    let tokens = lex(sources, id).map_err(message)?;
    let parsed = parse_file(sources, &tokens).map_err(message)?;
    let mut segments = Vec::new();
    if let Some(package) = parsed.package() {
        for segment in &package.segments {
            segments.push(sources.slice(segment.span).map_err(message)?);
        }
    }
    segments.push(file_name);
    Ok(segments.join("/"))
}
