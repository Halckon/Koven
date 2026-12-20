//! B05：按已验证的求值步骤立即应用形参契约。单条件的整根交付另有独立入口。
pub(crate) mod conditional;
pub(crate) mod iteration;
mod observe;
pub(crate) mod slots;
mod source;

use crate::{
    call_graph::{Body, Graph, Kind},
    host,
};
use lang_frontend::{
    name_resolution::{SourceUnitId, UnitSymbolId},
    parser::Expression,
    source::Span,
    type_checking::{
        CompilationUnitTypes, ParameterMode, UnitCallTarget, UnitExpressionId, UnitTypeId,
    },
};
use lang_frontend_kernel::input::{Edge, Span as Bytes, TypeClass};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    Copy,
    Move,
    Temporary,
    Shared,
    Inout,
    Reserve,
}

struct Root {
    name: Span,
    init: Span,
    ty: UnitTypeId,
    mode: ParameterMode,
    mutable: bool,
}

impl Root {
    fn delivery(&self, typed: &CompilationUnitTypes) -> Result<Effect, String> {
        match host::type_class(typed, self.ty)? {
            TypeClass::Copyable => Ok(Effect::Copy),
            _ if self.mode == ParameterMode::Value => Ok(Effect::Move),
            _ => Err("B05: unsupported move out of a borrowed parameter".into()),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Operand {
    call: UnitExpressionId,
    target: UnitCallTarget,
    argument: UnitExpressionId,
    // None 是显式 receiver，普通实参用声明顺序下标。
    parameter: Option<usize>,
    formal: Span,
    ty: UnitTypeId,
    span: Span,
    begin: Span,
    call_span: Span,
    root: Option<UnitSymbolId>,
    effect: Effect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Apply(Effect, UnitExpressionId),
    Activate(UnitExpressionId),
    End(UnitExpressionId),
}

pub(crate) type Diagnostic = (&'static str, Bytes, Bytes, Option<Bytes>);

pub(crate) struct Trace<'a> {
    typed: &'a CompilationUnitTypes,
    unit: SourceUnitId,
    return_operand: Option<(UnitSymbolId, Bytes)>,
    pub(crate) calls: BTreeSet<UnitExpressionId>,
    roots: BTreeMap<UnitSymbolId, Root>,
    operands: BTreeMap<UnitExpressionId, Operand>,
    pub(crate) events: Vec<Event>,
    pub(crate) errors: Vec<Diagnostic>,
}

impl Trace<'_> {
    // 两张 E2 表无法证明交付与借用之间的相对顺序。成功路径按源码边界独立核销：
    // 同一右括号先激活，再逆序退休，最后把嵌套调用结果交给外层实参。
    fn verify_source_order(&self) -> Result<(), String> {
        let mut expected = vec![];
        for a in self.operands.values() {
            if a.effect == Effect::Reserve {
                expected.push((
                    a.call_span.end(),
                    0,
                    Reverse(0),
                    Event::Activate(a.argument),
                ));
            }
            if matches!(a.effect, Effect::Reserve | Effect::Shared | Effect::Inout) {
                expected.push((
                    a.call_span.end(),
                    1,
                    Reverse(a.span.start()),
                    Event::End(a.argument),
                ));
            }
            expected.push((
                a.span.end(),
                2,
                Reverse(0),
                Event::Apply(a.effect, a.argument),
            ));
        }
        expected.sort_by_key(|&(end, phase, order, _)| (end, phase, order));
        if !expected
            .into_iter()
            .map(|(_, _, _, e)| e)
            .eq(self.events.iter().copied())
        {
            return Err("B05: different source evaluation or loan order".into());
        }
        Ok(())
    }

    /// 调用点传走的根，按实参完成求值的先后交给 A06。普通返回不在此列。
    pub(crate) fn moves(
        &self,
    ) -> impl Iterator<Item = (UnitExpressionId, UnitExpressionId, UnitSymbolId)> + '_ {
        self.events.iter().filter_map(|e| {
            let Event::Apply(Effect::Move, id) = e else {
                return None;
            };
            let a = &self.operands[id];
            Some((a.call, *id, a.root?))
        })
    }
}

#[derive(Default)]
struct State {
    moved: BTreeMap<UnitSymbolId, Span>,
    active: Vec<Operand>,
    errors: Vec<Diagnostic>,
    events: Vec<Event>,
}

impl State {
    fn reject(&mut self, code: &'static str, primary: Span, origin: Span, formal: Option<Span>) {
        self.errors.push((
            code,
            host::bytes(primary),
            host::bytes(origin),
            formal.map(host::bytes),
        ));
    }

    fn apply(&mut self, a: Operand, roots: &BTreeMap<UnitSymbolId, Root>) -> Result<(), String> {
        if let Some(symbol) = a.root {
            let root = &roots[&symbol];
            if let Some(&origin) = self.moved.get(&symbol) {
                self.reject("L0131", a.span, origin, Some(a.formal));
                return Ok(());
            }
            if a.effect == Effect::Inout && !root.mutable {
                self.reject("L0134", a.begin, root.name, Some(a.formal));
                return Ok(());
            }
            if a.effect == Effect::Reserve && root.mode == ParameterMode::Borrow {
                return Err("B05: unsupported mutation of a borrowed receiver".into());
            }
            // 普通 Inout 当场生效。只有预留中的接收者允许后续只读访问。
            let read = matches!(a.effect, Effect::Shared | Effect::Copy);
            if let Some(prior) = self
                .active
                .iter()
                .find(|p| p.root == a.root && (!read || p.effect == Effect::Inout))
            {
                self.reject("L0135", a.begin, prior.begin, Some(a.formal));
                return Ok(());
            }
            match a.effect {
                Effect::Move => {
                    self.moved.insert(symbol, a.span);
                }
                Effect::Shared | Effect::Inout | Effect::Reserve => self.active.push(a),
                _ => {}
            }
        }
        self.events.push(Event::Apply(a.effect, a.argument));
        Ok(())
    }

    fn finish(&mut self, call: UnitExpressionId) {
        // 相同根在内层调用期间可以有两个 token。仅退休本次调用的后缀。
        let start = self
            .active
            .iter()
            .position(|a| a.call == call)
            .unwrap_or(self.active.len());
        if let Some(&r) = self.active.get(start)
            && r.effect == Effect::Reserve
        {
            if let Some(other) = self.active[start + 1..].iter().find(|a| a.root == r.root) {
                self.reject("L0135", other.begin, r.begin, None);
            } else {
                self.events.push(Event::Activate(r.argument));
            }
        }
        for a in self.active.drain(start..).rev() {
            self.events.push(Event::End(a.argument));
        }
    }
}

pub(crate) fn reference<'a>(body: &Body<'a>, graph: &Graph<'_>) -> Result<Trace<'a>, String> {
    body.verify(graph)?;
    if graph.blocks.len() != 1 || !matches!(graph.blocks[graph.entry].edge, Edge::Return) {
        return Err("B05: unsupported control flow".into());
    }
    let f = body.facts();
    let roots = source::roots(body, None)?;
    let operands = source::operands(body, &graph.blocks[graph.entry].steps, &roots)?;
    let mut state = State::default();
    let mut calls = BTreeSet::new();
    let mut return_operand = None;
    for step in &graph.blocks[graph.entry].steps {
        // 嵌套调用先结束其自身借用，再把独立结果交给外层形参。
        if matches!(step.kind, Kind::Call(_)) {
            calls.insert(step.id);
            state.finish(step.id);
        }
        if let Some(&a) = operands.get(&step.id) {
            state.apply(a, &roots)?;
        }
        if let Expression::Return {
            value: Some(value), ..
        } = *f.expression(step.id.expression())?.payload()
        {
            let node = f.expression(value)?;
            match node.payload() {
                Expression::Name => {
                    let symbol = source::root(body, &roots, value)?;
                    roots[&symbol].delivery(f.typed)?;
                    // Op::Move 也表示已跟踪 Copyable 根的返回复制。
                    return_operand = Some((symbol, host::bytes(node.span())));
                    if let Some(&origin) = state.moved.get(&symbol) {
                        state.reject("L0131", node.span(), origin, None);
                    }
                }
                Expression::Call { .. } | Expression::Literal(_) => {}
                _ => return Err("B05: unsupported return operand".into()),
            }
        }
    }
    if !state.active.is_empty() {
        return Err("B05: missing call boundary".into());
    }
    state.errors.sort_by_key(|e| e.1);
    Ok(Trace {
        typed: f.typed,
        unit: f.unit,
        return_operand,
        calls,
        roots,
        operands,
        events: state.events,
        errors: state.errors,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Evidence {
    /// E2 只提供交付表内部与借用动作表内部的顺序。跨表顺序仅由源码证明。
    ObservedPerTable,
    /// 已核对交付，但本次条件资源延后且整轮借用动作目录缺席。
    DeliveriesOnly,
    Rejected,
    UnpublishedEnds(Vec<UnitExpressionId>),
}
