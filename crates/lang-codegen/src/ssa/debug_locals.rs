//! SSA 旁路源码调试绑定（SPEC-0527）：记录函数参数与局部 `val`/`var` 对应的源码名、实体与声明位置。
//! 不参与 SSA verifier 语义，不影响非 debug LLVM IR。

use lang_frontend::{
    name_resolution::{UnitSymbolId, ValidatedCompilationUnitNames},
    source::Span,
};

use super::model::{EntityId, Function, Origin};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DebugLocal {
    pub(crate) name: String,
    pub(crate) entity: EntityId,
    /// 函数参数使用 1-based 序号；局部 `val`/`var` 为 `None`。
    pub(crate) arg_index: Option<u32>,
    pub(crate) origin: Origin,
}

impl Function {
    pub(crate) fn add_debug_local(
        &mut self,
        name: String,
        entity: EntityId,
        arg_index: Option<u32>,
        origin: Origin,
    ) {
        if name.is_empty() || name == "_" {
            return;
        }
        self.debug_locals.push(DebugLocal {
            name,
            entity,
            arg_index,
            origin,
        });
    }
}

pub(crate) fn symbol_debug_info(
    names: &ValidatedCompilationUnitNames,
    symbol: UnitSymbolId,
) -> Option<(String, Span)> {
    let source = names
        .names()
        .source_units()
        .get(symbol.source_unit().index())?;
    let sym = source.resolution().symbols().get(symbol.symbol().index())?;
    Some((sym.name().to_owned(), sym.span()))
}
