//! 识别顶层入口函数 `main`；签名形状复用 frontend 的进程入口规则。

use lang_frontend::{
    name_resolution::{CompilationUnitNames, SourceUnitId, SymbolKind},
    type_checking::{BuiltinType, CompilationUnitTypes, UnitTypeKind},
};

/// 收集全部可作入口的 `main` 声明名称位置。签名不合法的同名函数不会被选为入口，不在其中。
pub(crate) fn entry_points(
    names: &CompilationUnitNames,
    typed: &CompilationUnitTypes,
) -> Vec<(SourceUnitId, usize, usize)> {
    names
        .index()
        .declarations()
        .iter()
        .filter(|declaration| {
            declaration.kind() == SymbolKind::Function
                && declaration.name() == "main"
                && typed
                    .process_entry_callable(declaration.id())
                    .is_some_and(|callable| {
                        // LSP 会话不登记内建 `Result`，`Result<Unit, E>` 在此总是未知类型；
                        // 无法与其他未知类型区分，因此一并保护。
                        matches!(
                            typed.types().get(callable.return_type()),
                            Some(UnitTypeKind::Builtin(BuiltinType::Unit) | UnitTypeKind::Error)
                        )
                    })
        })
        .map(|declaration| {
            let span = declaration.name_span();
            (declaration.source_unit(), span.start(), span.end())
        })
        .collect()
}
