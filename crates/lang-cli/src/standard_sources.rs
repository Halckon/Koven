//! 编译器自带 Koven 源码资产的加载边界；授权只绑定宿主新建的 SourceId。
use std::collections::BTreeSet;

use crate::{project::ProjectMode, unit_build::UnitBuildError};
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
const SYSTEM_PATH: &str = "koven/system/system.ko";
const SYSTEM_TEXT: &str = include_str!("../../lang-std/koven/system/system.ko");
const TRANSFORMS_PATH: &str = "koven/algorithms/transforms.ko";
const TRANSFORMS_TEXT: &str = include_str!("../../lang-std/koven/algorithms/transforms.ko");
const ASSERT_PATH: &str = "koven/test/assert.ko";
const ASSERT_TEXT: &str = include_str!("../../lang-std/koven/test/assert.ko");
const ITERATION_PATH: &str = "koven/algorithms/iteration.ko";
const ITERATION_TEXT: &str = include_str!("../../lang-std/koven/algorithms/iteration.ko");
const TIME_PATH: &str = "koven/time/time.ko";
const TIME_TEXT: &str = include_str!("../../lang-std/koven/time/time.ko");
const BIG_PATH: &str = "koven/math/big.ko";
const BIG_TEXT: &str = include_str!("../../lang-std/koven/math/big.ko");
const ENV_PATH: &str = "koven/system/environment.ko";
const ENV_TEXT: &str = include_str!("../../lang-std/koven/system/environment.ko");
const MEMBERS_PATH: &str = "koven/builtin/members.ko";
const MEMBERS_TEXT: &str = include_str!("../../lang-std/koven/builtin/members.ko");
const COLLECTIONS_PATH: &str = "koven/collections/collections.ko";
const COLLECTIONS_TEXT: &str = include_str!("../../lang-std/koven/collections/collections.ko");
const STANDARD_ROOT: &str = "koven-std";

/// 内嵌文本的常驻标准源码（逻辑路径、文本）；`display` 由 frontend 生成，另按 [`DISPLAY_PATH`]
/// 判断；仅测试模式追加的断言库另行处理。新增常驻标准源码须同时登记于此，[`available_standard_root`] 与 [`user_source_ids`] 共用。
const EMBEDDED_STANDARD: [(&str, &str); 19] = [
    (RANGE_PATH, RANGE_TEXT),
    (RESULT_PATH, RESULT_TEXT),
    (TEXT_PATH, TEXT_TEXT),
    (IO_PATH, IO_TEXT),
    (PAIR_PATH, PAIR_TEXT),
    (STDOUT_PATH, STDOUT_TEXT),
    (STDERR_PATH, STDERR_TEXT),
    (MATH_PATH, MATH_TEXT),
    (CONCURRENT_PATH, CONCURRENT_TEXT),
    (FILE_PATH, FILE_TEXT),
    (NET_PATH, NET_TEXT),
    (SYSTEM_PATH, SYSTEM_TEXT),
    (TRANSFORMS_PATH, TRANSFORMS_TEXT),
    (ITERATION_PATH, ITERATION_TEXT),
    (TIME_PATH, TIME_TEXT),
    (MEMBERS_PATH, MEMBERS_TEXT),
    (BIG_PATH, BIG_TEXT),
    (ENV_PATH, ENV_TEXT),
    (COLLECTIONS_PATH, COLLECTIONS_TEXT),
];

/// 逻辑路径是否属于 `mode` 下会追加的某份标准源码；断言库只在测试模式追加。
fn is_standard_path(path: &str, mode: ProjectMode) -> bool {
    path == DISPLAY_PATH
        || EMBEDDED_STANDARD
            .iter()
            .any(|(standard, _)| *standard == path)
        || (mode == ProjectMode::Test && path == ASSERT_PATH)
}

/// 单元中的用户源码，按输入顺序。按身份而非显示名判断：逻辑路径与源码文本都等于某份常驻
/// 内嵌标准源码的输入是标准源码，它们所在的 root 即标准 root。`display` 与仅测试模式追加的
/// 断言库（另需文本相同）还须与标准 root 同 root，且不来自磁盘文件：CLI 以规范化绝对路径登记
/// 用户文件名，宿主追加的源码只有相对的登记名。非测试模式不避让持有断言库路径的用户 root，
/// 用户 root 可能恰与标准 root 同名，此时靠后一条区分。用户文件只有逐字复制常驻标准源码且
/// 使用同一逻辑路径时才会被排除；这样的文件与真正的标准源码声明同一 package 与同名声明，
/// 在更早阶段即报错，不会走到所有权对照。
pub(crate) fn user_source_ids(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
) -> Vec<SourceId> {
    let text = |input: &SourceUnitInput<'_>| sources.source_text(input.source_id()).ok();
    let embedded = |input: &SourceUnitInput<'_>| {
        EMBEDDED_STANDARD.iter().any(|(path, standard)| {
            input.logical_path() == Some(*path) && text(input) == Some(*standard)
        })
    };
    let from_file = |input: &SourceUnitInput<'_>| {
        sources
            .source_file_name(input.source_id())
            .is_ok_and(|name| std::path::Path::new(name).is_absolute())
    };
    // 标准 root：持有常驻内嵌标准源码的 root；display 与断言库与它们同 root 追加。
    let standard_root = inputs
        .iter()
        .find(|input| embedded(input))
        .and_then(|input| input.root_identity());
    inputs
        .iter()
        .filter(|input| {
            let hosted = standard_root.is_some()
                && input.root_identity() == standard_root
                && !from_file(input);
            let display = input.logical_path() == Some(DISPLAY_PATH);
            let assertions =
                input.logical_path() == Some(ASSERT_PATH) && text(input) == Some(ASSERT_TEXT);
            !embedded(input) && !(hosted && (display || assertions))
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
    append_project_standard_sources(sources, descriptors, names, types, ProjectMode::Production)
}

pub(crate) fn append_project_standard_sources(
    sources: &mut SourceMap,
    descriptors: &mut Vec<UnitSourceDescriptor>,
    names: &mut NameEnvironment,
    types: &mut TypeEnvironment,
    mode: ProjectMode,
) -> Result<(), UnitBuildError> {
    // 进入时的 descriptor 全是用户源；按需源只看它们引用的 package，标准源之间的依赖按静态表补全。
    let users: Vec<SourceId> = descriptors
        .iter()
        .map(UnitSourceDescriptor::source_id)
        .collect();
    let demand = demand::demand(sources, &users)?;
    append_demanded_standard_sources(sources, descriptors, names, types, mode, &demand)
}

/// 测试用：追加全部标准源，供核对每份标准源的登记、身份与避让。
#[cfg(test)]
pub(crate) fn append_all_standard_sources(
    sources: &mut SourceMap,
    descriptors: &mut Vec<UnitSourceDescriptor>,
    names: &mut NameEnvironment,
    types: &mut TypeEnvironment,
) -> Result<(), UnitBuildError> {
    let demand = demand::Demand::all();
    append_demanded_standard_sources(
        sources,
        descriptors,
        names,
        types,
        ProjectMode::Production,
        &demand,
    )
}

fn append_demanded_standard_sources(
    sources: &mut SourceMap,
    descriptors: &mut Vec<UnitSourceDescriptor>,
    names: &mut NameEnvironment,
    types: &mut TypeEnvironment,
    mode: ProjectMode,
    demand: &demand::Demand,
) -> Result<(), UnitBuildError> {
    let root = available_standard_root(descriptors, mode);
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
    if demand.package("text") {
        let text = register(sources, descriptors.len(), TEXT_PATH, TEXT_TEXT)?;
        types
            .authorize_text_source(sources, text)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, TEXT_PATH, text));
    }
    append_builtin_display(sources, descriptors, names, &root).map_err(UnitBuildError::Source)?;
    if demand.package("io") {
        let io = register(sources, descriptors.len(), IO_PATH, IO_TEXT)?;
        names
            .authorize_path_text_source(sources, io)
            .map_err(UnitBuildError::Source)?;
        types
            .authorize_text_source(sources, io)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, IO_PATH, io));
    }
    let pair = register(sources, descriptors.len(), PAIR_PATH, PAIR_TEXT)?;
    names
        .authorize_pair_source(sources, pair)
        .map_err(UnitBuildError::Source)?;
    descriptors.push(UnitSourceDescriptor::new(&root, PAIR_PATH, pair));
    if demand.package("io") {
        let stdout = register(sources, descriptors.len(), STDOUT_PATH, STDOUT_TEXT)?;
        names
            .authorize_stdout_source(sources, stdout)
            .map_err(UnitBuildError::Source)?;
        types
            .authorize_stdout_source(sources, stdout)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, STDOUT_PATH, stdout));
    }
    if demand.package("io") {
        let stderr = register(sources, descriptors.len(), STDERR_PATH, STDERR_TEXT)?;
        names
            .authorize_stderr_source(sources, stderr)
            .map_err(UnitBuildError::Source)?;
        types
            .authorize_stderr_source(sources, stderr)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, STDERR_PATH, stderr));
    }
    if demand.package("math") {
        let math = register(sources, descriptors.len(), MATH_PATH, MATH_TEXT)?;
        types
            .authorize_math_source(sources, math)
            .map_err(UnitBuildError::StandardSource)?;
        // SPEC-0974：math 源另取可信扩展身份以声明 `pow` 扩展；复用范围扩展身份，不新增授权种类，
        // 也不授予 N1a producer 原语。
        types
            .authorize_range_extension_source(sources, math)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, MATH_PATH, math));
    }
    // SPEC-0915：koven.concurrent 追加在末尾，既有标准 descriptor 位置不变。
    if demand.package("concurrent") {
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
    }
    // SPEC-0926：koven.io.File 追加在末尾；同时授权文本原语以复用 UTF-8 检验与复制。
    if demand.package("io") {
        let file = register(sources, descriptors.len(), FILE_PATH, FILE_TEXT)?;
        types
            .authorize_text_source(sources, file)
            .map_err(UnitBuildError::StandardSource)?;
        types
            .authorize_file_source(sources, file)
            .map_err(UnitBuildError::StandardSource)?;
        // SPEC-1593：`FileHandle` 只在实际加载的 file 源内可命名。
        names
            .authorize_file_handle_source(sources, file)
            .map_err(UnitBuildError::Source)?;
        descriptors.push(UnitSourceDescriptor::new(&root, FILE_PATH, file));
    }
    // SPEC-0927：koven.net 追加在末尾，既有标准 descriptor 位置不变；token 类型与 socket 原语
    // 只在该实际源内可解析、可调用。
    if demand.package("net") {
        let net = register(sources, descriptors.len(), NET_PATH, NET_TEXT)?;
        names
            .authorize_net_source(sources, net)
            .map_err(UnitBuildError::Source)?;
        types
            .authorize_net_source(sources, net)
            .map_err(UnitBuildError::StandardSource)?;
        // SPEC-1032：NET3 主机名校验按字节读取 String，同 koven.io.File 授予文本原语。
        types
            .authorize_text_source(sources, net)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, NET_PATH, net));
    }
    // SPEC-0969：koven.system 追加在末尾，既有标准 descriptor 位置不变；只有该实际源可调用
    // 进程退出原语。
    if demand.package("system") {
        let system = register(sources, descriptors.len(), SYSTEM_PATH, SYSTEM_TEXT)?;
        types
            .authorize_system_source(sources, system)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, SYSTEM_PATH, system));
    }
    // SPEC-1591：transforms 常驻：`in`／`!in` 成员关系（无需 import）降低为它的私有算法。
    // SPEC-0980：koven.algorithms 只读集合算法追加在末尾，既有标准 descriptor 位置不变；
    // 只授予范围扩展身份（可信扩展来源），不授予范围 producer/构造原语。
    let transforms = register(sources, descriptors.len(), TRANSFORMS_PATH, TRANSFORMS_TEXT)?;
    types
        .authorize_range_extension_source(sources, transforms)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(
        &root,
        TRANSFORMS_PATH,
        transforms,
    ));
    // SPEC-0972：koven.algorithms 的只读高层成员追加在末尾，既有标准 descriptor 位置不变；
    // 复用范围扩展身份作为可信扩展来源，不新增第二套授权，也不授予 N1a producer 原语。
    if demand.package("algorithms") {
        let iteration = register(sources, descriptors.len(), ITERATION_PATH, ITERATION_TEXT)?;
        types
            .authorize_range_extension_source(sources, iteration)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, ITERATION_PATH, iteration));
    }
    // L6b：koven.time 追加在末尾，既有标准 descriptor 位置不变；授予时间原语与可信扩展身份。
    if demand.package("time") {
        let time = register(sources, descriptors.len(), TIME_PATH, TIME_TEXT)?;
        types
            .authorize_time_source(sources, time)
            .map_err(UnitBuildError::StandardSource)?;
        types
            .authorize_range_extension_source(sources, time)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, TIME_PATH, time));
    }
    // SPEC-1326：内建环境的只读成员追加在末尾，既有标准 descriptor 位置不变；文本原语身份
    // 同时授予可信扩展来源。
    let members = register(sources, descriptors.len(), MEMBERS_PATH, MEMBERS_TEXT)?;
    types
        .authorize_text_source(sources, members)
        .map_err(UnitBuildError::StandardSource)?;
    descriptors.push(UnitSourceDescriptor::new(&root, MEMBERS_PATH, members));
    // SPEC-1590：koven.math 的任意精度数值只在用户源导入时追加在末尾，既有标准 descriptor 位置
    // 不变；纯 Koven 算法，不取浮点原语。另取 big 身份，只限定 BigInt/BigDecimal 的构造来源。
    if demand.big_numbers() {
        let big = register(sources, descriptors.len(), BIG_PATH, BIG_TEXT)?;
        types
            .authorize_big_number_source(sources, big)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, BIG_PATH, big));
    }
    // SPEC-1594：只读环境变量只在用户源引用 `koven.system.getenv` 时追加在末尾，既有标准 descriptor
    // 位置不变；授予文本原语（按字节检查名字、严格解码值）与环境变量原语。
    if demand.environment() {
        let env = register(sources, descriptors.len(), ENV_PATH, ENV_TEXT)?;
        types
            .authorize_text_source(sources, env)
            .map_err(UnitBuildError::StandardSource)?;
        types
            .authorize_environment_source(sources, env)
            .map_err(UnitBuildError::StandardSource)?;
        descriptors.push(UnitSourceDescriptor::new(&root, ENV_PATH, env));
    }
    // 纯 Koven 通用集合试点：只在用户源引用 `koven.collections` 时追加在末尾，不申请任何授权。
    if demand.package("collections") {
        let collections = register(
            sources,
            descriptors.len(),
            COLLECTIONS_PATH,
            COLLECTIONS_TEXT,
        )?;
        descriptors.push(UnitSourceDescriptor::new(
            &root,
            COLLECTIONS_PATH,
            collections,
        ));
    }
    if mode == ProjectMode::Test {
        let assertions = register(sources, descriptors.len(), ASSERT_PATH, ASSERT_TEXT)?;
        descriptors.push(UnitSourceDescriptor::new(&root, ASSERT_PATH, assertions));
    }
    Ok(())
}

// 用户 root/path 不变；只避让实际重合的完整键，标准源共享同一宿主 root。
fn available_standard_root(descriptors: &[UnitSourceDescriptor], mode: ProjectMode) -> String {
    let occupied = descriptors
        .iter()
        .filter(|source| {
            source
                .logical_path()
                .is_some_and(|path| is_standard_path(path, mode))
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

mod demand;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod source_identity_tests;
