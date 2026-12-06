//! 对一条有限正常返回轨迹，按发生顺序记录整值资源的交付、覆盖和作用域清理。
use std::collections::BTreeMap;

use super::{ResourceId, check_effects, replay_events, validate_path, visit_returns};
use crate::Failure;
use crate::input::{BlockId, Input, LocalId, TypeClass};
use crate::ownership::{check_validated_flow, validate_flow_input};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instance {
    pub site: ResourceId,
    /// 构造该实例的程序点在本轨迹中的执行序号，从 1 开始。
    pub occurrence: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    Move,
    Own {
        argument: usize,
    },
    /// RHS 正常求值后，在保存新实例前析构目标槽仍持有的旧实例。
    Overwrite,
    /// 显式作用域结束，回收当前仍由该槽持有的实例。
    StorageDead,
    Return,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// path 中的块位置，从 0 开始。同一块在循环里可以多次出现。
    pub step: usize,
    /// 返回边界位于最后一条语句之后。
    pub statement: usize,
    pub owner: LocalId,
    pub instance: Instance,
    pub disposition: Disposition,
}

/// 所有移动槽都参与整图检查，只有词法资源产生实例事件。每次重放独立计算实例和义务。
pub struct Replay<'a> {
    input: &'a Input,
}

impl<'a> Replay<'a> {
    pub fn new(input: &'a Input) -> Result<Self, Failure> {
        validate_flow_input(input)?;
        check_validated_flow(input)?;
        Ok(Self { input })
    }

    pub fn replay(&self, path: &[BlockId]) -> Result<Vec<Event>, Failure> {
        let mut events = Vec::new();
        self.visit_path(path, |event| events.push(event))?;
        Ok(events)
    }

    fn visit_path(&self, path: &[BlockId], mut emit: impl FnMut(Event)) -> Result<(), Failure> {
        validate_path(self.input, path)?;
        let mut state = TraceState::default();
        // 八步内最多比较 28 次。大图上的短路也可省去整图计数表，
        // 但把额外的前缀比较限制在块数的 1/32 以内，避免长循环反复扫描。
        let steps = path.len();
        let blocks = self.input.blocks.len();
        let scan = steps <= 8 || steps.saturating_mul(steps) <= blocks / 16;
        let mut visits = (!scan).then(|| vec![0; blocks]);
        for (step, &id) in path.iter().enumerate() {
            check_effects(self.input, &self.input.blocks[id])?;
            let occurrence = match &mut visits {
                Some(counts) => {
                    counts[id] += 1;
                    counts[id]
                }
                None => 1 + path[..step].iter().filter(|&&prior| prior == id).count(),
            };
            state.visit(self.input, step, id, occurrence, &mut emit)?;
        }
        state.finish(self.input, path, emit);
        Ok(())
    }

    pub fn verify(&self, path: &[BlockId], candidate: &[Event]) -> Result<(), Failure> {
        let mut remaining = candidate.iter();
        let mut mismatch = false;
        // 即使候选已不匹配，也要完成回放，让路径后续的输入错误保持优先。
        self.visit_path(path, |event| {
            if remaining.next() != Some(&event) {
                mismatch = true;
            }
        })?;
        if mismatch || remaining.next().is_some() {
            return Err(Failure::Invalid(
                "resource trace does not match the selected path",
            ));
        }
        Ok(())
    }
}

/// 验证整图后重放单条路径。多次查询同图可复用 Replay。
pub fn replay(input: &Input, path: &[BlockId]) -> Result<Vec<Event>, Failure> {
    Replay::new(input)?.replay(path)
}

/// 枚举预算内每条完整的无环返回路径，保留途中交付、显式离域和返回事件，以及无事件路径。
pub fn all_returns(input: &Input) -> Result<BTreeMap<Vec<BlockId>, Vec<Event>>, Failure> {
    validate_flow_input(input)?;
    let order = crate::graph::validated_dag_order(input)?;
    crate::ownership::check_dag(input, &order)?;
    let mut traces = BTreeMap::new();
    visit_returns(
        input,
        &order,
        (TraceState::default(), Vec::new()),
        |step, id, (state, events)| state.visit(input, step, id, 1, |event| events.push(event)),
        |path, (state, mut events)| {
            state.finish(input, &path, |event| events.push(event));
            traces.insert(path, events);
            Ok(())
        },
    )?;
    Ok(traces)
}

#[derive(Clone, Default)]
struct TraceState {
    owners: BTreeMap<LocalId, Instance>,
}

impl TraceState {
    fn visit(
        &mut self,
        input: &Input,
        step: usize,
        id: BlockId,
        occurrence: usize,
        mut emit: impl FnMut(Event),
    ) -> Result<(), Failure> {
        replay_events(
            input,
            id,
            &mut self.owners,
            // 轨迹只为词法资源建立实例。
            |local| input.types[input.locals[local].ty] == TypeClass::LexicalResource,
            |site| Instance { site, occurrence },
            |statement, disposition, owner, instance| {
                emit(Event {
                    step,
                    statement,
                    owner,
                    instance,
                    disposition,
                });
            },
        )
    }

    fn finish(self, input: &Input, path: &[BlockId], mut emit: impl FnMut(Event)) {
        let step = path.len() - 1;
        let statement = input.blocks[path[step]].statements.len();
        for (owner, instance) in self.owners.into_iter().rev() {
            emit(Event {
                step,
                statement,
                owner,
                instance,
                disposition: Disposition::Return,
            });
        }
    }
}

/// 同一实例的交付地点、所在轮次、持有者及动作次序都必须与候选一致。
pub fn verify(input: &Input, path: &[BlockId], candidate: &[Event]) -> Result<(), Failure> {
    Replay::new(input)?.verify(path, candidate)
}
