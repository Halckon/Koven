//! ADR-0053：只在部分入边上移走的资源绑定。前端在这里发布哪条边留下、哪条边移走，以及哪个析构点按条件析构。
use std::collections::{HashMap, HashSet};

use super::UnitDropPoint;
use crate::{
    name_resolution::UnitSymbolId,
    type_checking::{UnitExpressionId, UnitStatementId},
};

/// 通向合流处的一条边；两个循环字段都以循环语句自身为准。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnitConditionalOwnerEdge {
    /// `if`、`when`、短路运算或 Elvis 的某个分支正常离开。
    Branch {
        /// 控制表达式。
        control: UnitExpressionId,
        /// 与 `BranchExit` 相同的分支编号。
        branch: usize,
    },
    /// `break` 或 `continue`。
    Jump(UnitExpressionId),
    /// 首次进入循环。
    LoopEntry(UnitStatementId),
    /// 循环体正常结束，回到循环开头。
    LoopBackedge(UnitStatementId),
    /// 条件为假或元素取尽，正常离开循环。
    LoopExit(UnitStatementId),
}

impl UnitConditionalOwnerEdge {
    /// 与析构点重合的边；其余析构点不是合流的入边。
    #[must_use]
    pub const fn at(point: UnitDropPoint) -> Option<Self> {
        match point {
            UnitDropPoint::BranchExit { control, branch } => Some(Self::Branch { control, branch }),
            UnitDropPoint::ControlTransfer(jump) => Some(Self::Jump(jump)),
            UnitDropPoint::LoopExit(statement) => Some(Self::LoopExit(statement)),
            _ => None,
        }
    }
}

/// 绑定在一条入边上的状态，决定后端怎样填写隐藏的 `T?`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnitConditionalOwnerState {
    /// 仍持有：值移入隐藏槽。
    Held,
    /// 已移走：隐藏槽置空。
    Moved,
    /// 已经在隐藏槽中，原样带过。
    Conditional,
}

/// 整个编译单元的条件拥有事实；没有条件移走时为空。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitConditionalOwners {
    edges: HashMap<UnitConditionalOwnerEdge, Vec<(UnitSymbolId, UnitConditionalOwnerState)>>,
    /// 按发布次序排列的绑定，供后端确定地准备存储类型。
    symbols: Vec<UnitSymbolId>,
    drops: HashSet<(UnitDropPoint, UnitSymbolId)>,
}

impl UnitConditionalOwners {
    /// 该边上需要改写隐藏槽的绑定，按声明次序。
    #[must_use]
    pub fn edge(
        &self,
        edge: UnitConditionalOwnerEdge,
    ) -> &[(UnitSymbolId, UnitConditionalOwnerState)] {
        self.edges.get(&edge).map_or(&[], Vec::as_slice)
    }

    /// 该析构点释放的是隐藏槽，而不是绑定本身。
    #[must_use]
    pub fn drops_at(&self, point: UnitDropPoint, symbol: UnitSymbolId) -> bool {
        self.drops.contains(&(point, symbol))
    }

    /// 需要隐藏槽的绑定。
    #[must_use]
    pub fn symbols(&self) -> &[UnitSymbolId] {
        &self.symbols
    }

    pub(super) fn publish(
        &mut self,
        edge: UnitConditionalOwnerEdge,
        symbol: UnitSymbolId,
        state: UnitConditionalOwnerState,
    ) {
        if !self.symbols.contains(&symbol) {
            self.symbols.push(symbol);
        }
        self.edges.entry(edge).or_default().push((symbol, state));
    }

    pub(super) fn publish_drop(&mut self, point: UnitDropPoint, symbol: UnitSymbolId) {
        self.drops.insert((point, symbol));
    }

    pub(super) fn extend(&mut self, other: Self) {
        self.edges.extend(other.edges);
        self.symbols.extend(other.symbols);
        self.drops.extend(other.drops);
    }
}
