//! 测试入口：在合成源码中按名称或区间选择顶层函数，调用生产投影
//! `lang_frontend::ownership_checking::kernel_projection`（SPEC-0960）。
use crate::host::{
    function, function_in_source, with_source, with_standard_source, with_trusted_ranges,
};
use lang_frontend::{
    name_resolution::{CompilationUnitNames, SymbolKind},
    ownership_checking::kernel_projection::project_function,
    parser::SyntaxAst,
    source::SourceId,
    type_checking::CompilationUnitTypes,
};

pub(crate) use lang_frontend::ownership_checking::kernel_projection::Projection;

// 语料统计改用 `project_range`；按名称选择只供集成测试使用。
#[allow(dead_code)]
pub(crate) fn project(source: &str, function_name: &str) -> Result<Projection, String> {
    with_source(source, |ast, names, typed| {
        let decl = function(names, function_name)?;
        project_function(source, ast, names, typed, decl)
    })
}

/// 在带标准源码的单元中投影 `file_name` 文件里的函数（见 `host::standard`）。只有语料统计与
/// `general_standard` 使用。
#[allow(dead_code)]
pub(crate) fn project_with_standard(
    source: &str,
    file_name: &str,
    function_name: &str,
) -> Result<Projection, String> {
    with_standard_source(source, file_name, |ast, names, typed, user| {
        let decl = function_in_source(names, user, function_name)?;
        project_function(source, ast, names, typed, decl)
    })
}

/// 在取代 `ranges.ko` 的受信源码中按名称投影函数（见 `host::standard::replacing_ranges`）。只有
/// `general_carrier_results` 使用。
#[allow(dead_code)]
pub(crate) fn project_trusted_ranges(
    ranges: &str,
    function_name: &str,
) -> Result<Projection, String> {
    with_trusted_ranges(ranges, |ast, names, typed, user| {
        let decl = function_in_source(names, user, function_name)?;
        project_function(ranges, ast, names, typed, decl)
    })
}

/// 按源码区间 `[start, end)` 选择顶层函数并投影：重载的同名函数按位置区分。`file_name` 为
/// Some 时在带标准源码的单元中分析（见 `host::standard`）。只有语料统计与 `general_overloads`
/// 使用。
#[allow(dead_code)]
pub(crate) fn project_range(
    source: &str,
    file_name: Option<&str>,
    (start, end): (usize, usize),
) -> Result<Projection, String> {
    let select = |ast: &SyntaxAst,
                  names: &CompilationUnitNames,
                  typed: &CompilationUnitTypes,
                  user: SourceId| {
        // 区间内名称最靠前的函数声明就是该顶层函数；体内的局部函数名称都在它之后。
        let decl = names
            .index()
            .declarations()
            .iter()
            .filter(|d| {
                let at = d.name_span();
                at.source_id() == user
                    && d.kind() == SymbolKind::Function
                    && start <= at.start()
                    && at.start() < end
            })
            .min_by_key(|d| d.name_span().start())
            .ok_or("missing function in the selected range")?;
        project_function(source, ast, names, typed, decl)
    };
    match file_name {
        Some(file_name) => with_standard_source(source, file_name, select),
        None => with_source(source, |ast, names, typed| {
            let [unit] = names.index().source_units() else {
                return Err("function lookup requires a single source unit".into());
            };
            select(ast, names, typed, unit.source_id())
        }),
    }
}

