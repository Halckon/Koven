//! SSA 旁路源码调试绑定（SPEC-0527）：记录函数参数与局部 `val`/`var` 对应的源码名、实体与声明/重赋值位置。
//! 不参与 SSA verifier 语义，不影响非 debug LLVM IR。

use lang_frontend::{
    name_resolution::{UnitSymbolId, ValidatedCompilationUnitNames},
    source::Span,
};

use super::model::{BlockId, EntityId, Function, InstructionId, Origin};

/// 某次源码绑定或 `var` 重赋值在 SSA 中的精确定义点。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DebugLocalUpdate {
    pub(crate) entity: EntityId,
    /// 定义所在的 SSA 基本块；`None` 表示退回按 `entity` 自身定义指令定位。
    pub(crate) block: Option<BlockId>,
    /// 若存在，表示在同基本块中紧邻该赋值之前（或作为该赋值结果）的 SSA 指令之后写入调试槽。
    pub(crate) after_instruction: Option<InstructionId>,
    pub(crate) origin: Origin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DebugLocal {
    pub(crate) name: String,
    pub(crate) entity: EntityId,
    /// 全部声明/重赋值/合流写入点（按程序顺序）；为空时按 `entity` 单点定位。
    pub(crate) updates: Vec<DebugLocalUpdate>,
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
        self.add_debug_local_with_updates(name, entity, Vec::new(), arg_index, origin);
    }

    pub(crate) fn add_debug_local_with_updates(
        &mut self,
        name: String,
        entity: EntityId,
        updates: Vec<DebugLocalUpdate>,
        arg_index: Option<u32>,
        origin: Origin,
    ) {
        if name.is_empty() || name == "_" {
            return;
        }
        self.debug_locals.push(DebugLocal {
            name,
            entity,
            updates,
            arg_index,
            origin,
        });
    }

    pub(crate) fn append_debug_local_update(&mut self, name: &str, update: DebugLocalUpdate) {
        let Some(local) = self
            .debug_locals
            .iter_mut()
            .rev()
            .find(|local| local.name == name)
        else {
            return;
        };
        if local.updates.is_empty() {
            local.updates.push(DebugLocalUpdate {
                entity: local.entity,
                block: None,
                after_instruction: None,
                origin: local.origin.clone(),
            });
        }
        local.updates.push(update);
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
