//! SPEC-1048 B06 的固定输入。循环可经 (false, _)、(true, false)、(true, true) 运行零至两轮。
pub(crate) const CONDITIONAL: &str =
    include_str!("../../../differential_cases/cleanup-conditional-after-join.ko");
pub(crate) const REINITIALIZED: &str =
    include_str!("../../../differential_cases/cleanup-reinitialized-after-join.ko");
pub(crate) const EARLY: &str =
    include_str!("../../../differential_cases/cleanup-conditional-early-return-control.ko");
pub(crate) const LIVE: &str =
    include_str!("../../../differential_cases/cleanup-live-replacement.ko");
pub(crate) const LOOP: &str = r#"
class Resource(val name: String) { deinit() { println(this.name) } }
fun atJoin(first: Boolean, second: Boolean): Unit {
    val outer = Resource("outer")
    var current = first
    var next = second
    while (current) {
        current = next
        next = false
        val a = Resource("a")
        val b = Resource("b")
    }
}
"#;
pub(crate) const STRAIGHT: &str = r#"
class Resource(val name: String) { deinit() { println(this.name) } }
fun consume(own item: Resource): Unit { println("consume") }
fun atJoin(): Unit {
    val original = Resource("original")
    val unrelated = Resource("unrelated")
    consume(original)
}
"#;

/// 两个同签名目标互斥消费同一根，单看资源去向无法区分哪个函数被调用。
pub(crate) fn exclusive() -> String {
    include_str!("../../../differential_cases/cleanup-call-targets.ko").replace(
        "if (flag) println(\"branch\")\n    left(first)\n    right(second)",
        "if (flag) { left(first) } else { right(first) }",
    )
}

mod lower;
use crate::{call_graph::Unit, host::bytes};
use lang_frontend::{
    name_resolution::{DeclarationId, UnitSymbolId},
    ownership_checking::{
        CompilationUnitOwnership, OwnershipDeferredReason, UnitDropPoint, UnitDropTarget,
        UnitValueDeliveryKind,
    },
    source::Span,
    type_checking::{UnitExpressionId, ValidatedCompilationUnitTypes},
};
use lang_frontend_kernel::{
    cleanup::{
        OwnerResources, flow_flags,
        trace::{self, Event, Replay},
    },
    input::{BlockId, Edge, Input},
};
pub(crate) use lower::lower;
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Comparison {
    Match,
    Deferred {
        deliveries: usize,
        drops: usize,
        conditional: usize,
        unpublished: usize,
    },
    Different(String),
}

pub(crate) struct Delivery {
    call: UnitExpressionId,
    argument: UnitExpressionId,
    pub(crate) root: UnitSymbolId,
    span: Span,
    formal: Span,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NamedDrop {
    point: UnitDropPoint,
    pub(crate) root: UnitSymbolId,
    origin: Span,
}

type Traces = BTreeMap<Vec<BlockId>, Vec<Event>>;

pub(crate) struct Reference<'a> {
    pub(crate) input: Input,
    /// 与 `input.callees` 同下标。中立签名相同的调用仍可选择不同的声明。
    pub(crate) declarations: Vec<DeclarationId>,
    pub(crate) traces: Traces,
    typed: &'a ValidatedCompilationUnitTypes,
    span: Span,
    branch: Option<UnitExpressionId>,
    roots: Vec<UnitSymbolId>,
    pub(crate) deliveries: Vec<Delivery>,
    pub(crate) drops: Vec<NamedDrop>,
    conditional: usize,
}

// 无环图走既有完整枚举。单个直线 while 仅检查零、一、两次回边。
fn loop_paths(input: &Input) -> Result<Traces, String> {
    let Edge::Goto(header) = input.blocks[input.entry].edge else {
        return Err("B06: missing loop entry".into());
    };
    let Edge::Branch(round, exit) = input.blocks[header].edge else {
        return Err("B06: missing loop test".into());
    };
    let replay = Replay::new(input).map_err(|e| format!("{e:?}"))?;
    let mut path = vec![input.entry, header];
    let mut traces = BTreeMap::new();
    for _ in 0..=2 {
        path.push(exit);
        traces.insert(
            path.clone(),
            replay.replay(&path).map_err(|e| format!("{e:?}"))?,
        );
        path.pop();
        path.extend([round, header]);
    }
    Ok(traces)
}

pub(crate) fn project<'a>(unit: &'a Unit<'_>, name: &str) -> Result<Reference<'a>, String> {
    let source = lower(unit, name)?;
    let (roots, deliveries) = source.resolve_bindings()?;
    let input = &source.input;
    let traces = if source.iteration.is_some() {
        loop_paths(input)?
    } else {
        trace::all_returns(input).map_err(|e| format!("{e:?}"))?
    };
    let plan = flow_flags(input).map_err(|e| format!("{e:?}"))?;
    let mut drops = Vec::new();
    let mut conditional = 0;
    let mut record = |point, slot: &OwnerResources| -> Result<(), String> {
        if !slot.always_owned {
            conditional += 1;
            return Ok(());
        }
        // 前端只发布静态诊断位置。合流保留最早来源，动态轮次仍在每条 trace 内核对。
        let origin = slot
            .origins
            .iter()
            .map(|site| {
                let step = &input.blocks[site.block].statements[site.init_index];
                source.origins[&step.span]
            })
            .min_by_key(|origin| origin.start())
            .ok_or("B06: empty origin set")?;
        drops.push(NamedDrop {
            point,
            root: roots[slot.owner],
            origin,
        });
        Ok(())
    };
    for (block, body) in input.blocks.iter().enumerate() {
        for (index, step) in body.statements.iter().enumerate() {
            if let Some(slot) = plan.overwrites.get(&(block, index)) {
                record(source.overwrites[&step.span], slot)?;
            }
            if let Some(slot) = plan.storage_ends.get(&(block, index)) {
                record(
                    source.iteration.ok_or("B06: missing iteration scope")?,
                    slot,
                )?;
            }
        }
        for slot in plan.returns.get(&block).into_iter().flatten() {
            record(source.exits[block], slot)?;
        }
    }
    Ok(Reference {
        input: source.input,
        declarations: source.declarations,
        traces,
        typed: unit.validated,
        span: source.span,
        branch: source.branch,
        roots,
        deliveries,
        drops,
        conditional,
    })
}

impl Reference<'_> {
    pub(crate) fn moves(
        &self,
    ) -> impl Iterator<Item = (UnitExpressionId, UnitExpressionId, UnitSymbolId)> + '_ {
        self.deliveries.iter().map(|m| (m.call, m.argument, m.root))
    }

    /// 只对照调用者的整根交付和具名资源析构；临时量、被调方及动态实例不属于公开动作表。
    pub(crate) fn compare(&self, owned: &CompilationUnitOwnership) -> Result<Comparison, String> {
        if !owned.is_compatible_with(self.typed) {
            return Err("B06: different Phase 2 analysis".into());
        }
        if !owned.diagnostics().is_empty() {
            return Ok(Comparison::Different(format!(
                "frontend rejected: {:?}",
                owned.diagnostics()
            )));
        }
        let deferred = match owned.deferred() {
            [] => false,
            [row]
                if row.reason() == OwnershipDeferredReason::ResourceLifetime
                    && Some(row.expression()) == self.branch =>
            {
                true
            }
            _ => return Err(format!("B06: other deferred facts: {:?}", owned.deferred())),
        };
        let inside = |s: Span| {
            s.source_id() == self.span.source_id()
                && self.span.start() <= s.start()
                && s.end() <= self.span.end()
        };
        let mut deliveries = owned.value_deliveries().iter().filter(|d| inside(d.span()));
        for expected in &self.deliveries {
            if !deliveries.next().is_some_and(|d| {
                d.call() == expected.call
                    && d.argument() == expected.argument
                    && d.kind() == UnitValueDeliveryKind::Move
                    && d.place()
                        .is_some_and(|p| p.is_root() && p.root() == expected.root)
                    && d.span() == expected.span
                    && d.parameter_span() == Some(expected.formal)
            }) {
                return Ok(Comparison::Different(format!(
                    "missing or different move at {:?}",
                    bytes(expected.span)
                )));
            }
        }
        if deliveries.next().is_some() {
            return Ok(Comparison::Different("extra delivery".into()));
        }
        let mut actual = Vec::new();
        for fact in owned.drops() {
            if let UnitDropTarget::Named(root) = fact.target()
                && (self.roots.contains(&root) || inside(fact.value_origin()))
            {
                if fact.is_conditional_temporary() {
                    return Ok(Comparison::Different("named drop marked temporary".into()));
                }
                actual.push(NamedDrop {
                    point: fact.point(),
                    root,
                    origin: fact.value_origin(),
                });
            }
        }
        // 未满足前端的条件资源交接时，整个源的 drop 表都可能不发布。
        // 一旦发布任何一行，就必须逐项核对所有无条件清理。
        let unpublished = if deferred && owned.drops().is_empty() {
            self.drops.len()
        } else {
            0
        };
        if unpublished == 0 && actual != self.drops {
            return Ok(Comparison::Different(format!(
                "named drops: {actual:?}, expected {:?}",
                self.drops
            )));
        }
        if deferred != (self.conditional != 0) {
            return Ok(Comparison::Different(
                "different conditional ownership at join".into(),
            ));
        }
        Ok(if deferred {
            Comparison::Deferred {
                deliveries: self.deliveries.len(),
                drops: actual.len(),
                conditional: self.conditional,
                unpublished,
            }
        } else {
            Comparison::Match
        })
    }
}
