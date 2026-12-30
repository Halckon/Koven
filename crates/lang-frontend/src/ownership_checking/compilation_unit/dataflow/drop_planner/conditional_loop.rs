//! ADR-0053 循环部分：外层资源在循环体内移走时，按循环开头与出口的各条入边决定条件拥有。
use std::collections::BTreeSet;

use super::{
    DropPlanner, ExpressionId, OwnedValue, StatementId, UnitStatementId, UnitSymbolId, ValueState,
};
use crate::{
    ownership_checking::{UnitConditionalOwnerEdge as Edge, UnitConditionalOwnerState as Custody},
    parser::VariableKind,
};

/// 正在规划的循环；只在条件槽重跑中建立。
pub(super) struct Loop {
    statement: StatementId,
    /// 循环语句所在的词法深度；更深的绑定属于循环体，不参与合流。
    depth: usize,
    /// 循环开头即为条件拥有的绑定，每条回边都要重新填写隐藏槽。
    header: Vec<UnitSymbolId>,
    /// 循环开头必定持有的资源，每条回边都必须仍持有。
    held: Vec<UnitSymbolId>,
    /// 各 `break` 边上外层资源的状态。
    breaks: Vec<(Edge, ValueState)>,
}

impl DropPlanner<'_, '_> {
    /// 首次进入循环之前。循环体可能把移走后的绑定带回开头，因此先按“可能已移走”改为条件拥有；
    /// 所有权检查已保证开头到重新赋值之间没有读取。
    #[inline(never)]
    pub(super) fn begin_conditional_loop(
        &mut self,
        statement: StatementId,
        body: StatementId,
        state: &mut ValueState,
    ) {
        if !self.checker.conditional_slots {
            return;
        }
        let moved = self.checker.loop_moved.get(&body.index());
        let mut entering = state
            .values
            .iter()
            .filter(|value| {
                (state.is_conditional(value.symbol)
                    || moved.is_some_and(|moved| moved.contains(&value.symbol)))
                    && self.fits_conditional_slot(value.symbol, state)
            })
            .cloned()
            .collect::<Vec<_>>();
        entering.extend(self.reinitialized_in_loop(statement, state));
        entering.sort_by_key(|value| value.declaration.start());
        let edge = Edge::LoopEntry(UnitStatementId::new(self.checker.source_unit, statement));
        for value in &entering {
            self.enter_conditional(edge, value, state);
        }
        let held = state
            .values
            .iter()
            .filter(|value| {
                !state.is_conditional(value.symbol) && !self.is_asap_owner(value.symbol, state)
            })
            .map(|value| value.symbol)
            .collect();
        self.conditional_owner.loops.push(Loop {
            statement,
            depth: self.scope_depth,
            header: entering.iter().map(|value| value.symbol).collect(),
            held,
            breaks: Vec::new(),
        });
    }

    /// 进入循环时已移走、循环内又提到的外层 `var`。读取会被 L0131 拒绝，提到它就意味着重新赋值。
    fn reinitialized_in_loop(&self, statement: StatementId, state: &ValueState) -> Vec<OwnedValue> {
        let nodes = self.checker.parsed.ast();
        let Ok(span) = nodes.statements().get(statement).map(|node| node.span()) else {
            return Vec::new();
        };
        let lambda = state
            .lambda
            .and_then(|lambda| nodes.expressions().get(lambda).ok())
            .map(|node| node.span());
        let mentioned = self
            .checker
            .references_by_span
            .range((span.start(), 0)..(span.end(), 0))
            .map(|(_, &symbol)| symbol)
            .collect::<BTreeSet<_>>();
        mentioned
            .into_iter()
            .filter_map(|symbol| {
                let depth = *self.binding_depths.get(&symbol)?;
                let declaration = self.checker.symbol_span(symbol).ok()?;
                (state.position(symbol).is_none()
                    && depth <= self.scope_depth
                    && !(span.start() <= declaration.start() && declaration.end() <= span.end())
                    && lambda.is_none_or(|lambda| {
                        lambda.start() <= declaration.start() && declaration.end() <= lambda.end()
                    })
                    && self.checker.variable_kinds.get(&symbol) == Some(&VariableKind::Var)
                    && self.checker.is_move_only_variable(symbol)
                    && self.fits_conditional_slot(symbol, state))
                .then_some(OwnedValue {
                    indexed_generation: None,
                    owner: None,
                    symbol,
                    origin: declaration,
                    declaration,
                    scope_depth: depth,
                })
            })
            .collect()
    }

    /// 循环体正常结束或 `continue`：开头为条件拥有的绑定重新填写隐藏槽。
    pub(super) fn conditional_loop_backedge(
        &mut self,
        jump: Option<ExpressionId>,
        state: &ValueState,
    ) {
        let Some(frame) = self.conditional_owner.loops.last() else {
            return;
        };
        let source_unit = self.checker.source_unit;
        let edge = match jump {
            Some(jump) => Edge::Jump(self.checker.unit_expression(jump)),
            None => Edge::LoopBackedge(UnitStatementId::new(source_unit, frame.statement)),
        };
        let rows = frame
            .header
            .iter()
            .map(|&symbol| (symbol, state.custody(symbol)))
            .collect::<Vec<_>>();
        // 开头必定持有的资源在回边上也必须持有，其余外层资源不可能在此出现；
        // 否则说明没有按上面的规则分类，不发布事实而是推迟。
        let consistent = frame
            .held
            .iter()
            .all(|&symbol| state.custody(symbol) == Custody::Held)
            && state.values.iter().all(|value| {
                value.scope_depth > frame.depth
                    || self.is_asap_owner(value.symbol, state)
                    || frame.header.contains(&value.symbol)
                    || frame.held.contains(&value.symbol)
            });
        if !consistent {
            self.defer_conditional_loop();
            return;
        }
        for (symbol, custody) in rows {
            self.conditional_owner.facts.publish(edge, symbol, custody);
        }
    }

    pub(super) fn conditional_loop_jump(
        &mut self,
        jump: ExpressionId,
        is_continue: bool,
        state: &ValueState,
    ) {
        if self.conditional_owner.loops.is_empty() {
            return;
        }
        if is_continue {
            self.conditional_loop_backedge(Some(jump), state);
            return;
        }
        let edge = Edge::Jump(self.checker.unit_expression(jump));
        if let Some(frame) = self.conditional_owner.loops.last_mut() {
            frame.breaks.push((edge, state.clone()));
        }
    }

    /// 循环之后：合并条件为假（或取尽）的边与各 `break` 边上的外层资源。
    #[inline(never)]
    pub(super) fn finish_conditional_loop(
        &mut self,
        statement: StatementId,
        exhausts: bool,
        state: &mut ValueState,
    ) {
        if self
            .conditional_owner
            .loops
            .last()
            .is_none_or(|frame| frame.statement != statement)
        {
            return;
        }
        let Some(frame) = self.conditional_owner.loops.pop() else {
            return;
        };
        let mut exits = Vec::with_capacity(frame.breaks.len() + 1);
        if exhausts {
            let edge = Edge::LoopExit(UnitStatementId::new(self.checker.source_unit, statement));
            exits.push((edge, state.clone()));
        }
        exits.extend(frame.breaks);
        if exits.is_empty() {
            return;
        }
        let mut outer = Vec::<OwnedValue>::new();
        for (_, exit) in &exits {
            for value in &exit.values {
                if value.scope_depth <= frame.depth
                    && !self.is_asap_owner(value.symbol, exit)
                    && outer.iter().all(|seen| seen.symbol != value.symbol)
                {
                    outer.push(value.clone());
                }
            }
        }
        outer.sort_by_key(|value| value.declaration.start());
        // 进入循环时持有、所有出口上都已移走的资源，循环之后不再持有。
        let gone = state
            .values
            .iter()
            .filter(|value| {
                !self.is_asap_owner(value.symbol, state)
                    && outer.iter().all(|kept| kept.symbol != value.symbol)
            })
            .map(|value| value.symbol)
            .collect::<Vec<_>>();
        for symbol in gone {
            state.take(symbol);
        }
        for value in outer {
            let symbol = value.symbol;
            let first = exits[0].1.custody(symbol);
            if exits.iter().all(|(_, exit)| exit.custody(symbol) == first) {
                if state.position(symbol).is_none() {
                    state.insert(value.clone());
                }
                if first == Custody::Conditional {
                    state.mark_conditional(symbol);
                } else {
                    state.clear_conditional(symbol);
                }
            } else if self.fits_conditional_slot(symbol, state) {
                for (edge, exit) in &exits {
                    let custody = exit.custody(symbol);
                    self.conditional_owner.facts.publish(*edge, symbol, custody);
                }
                state.hold_conditionally(&value);
            } else {
                self.defer_conditional_loop();
            }
        }
    }

    fn defer_conditional_loop(&mut self) {
        debug_assert!(self.conditional_owner.taken.is_some());
        if let Some(taken) = self.conditional_owner.taken {
            self.defer_resource(taken);
        }
    }
}
