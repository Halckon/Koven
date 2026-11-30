//! 对一条有限正常返回轨迹，记录整值资源每次构造后的交付及返回处的本地清理义务。
use std::collections::BTreeMap;

use super::{ResourceId, check_effects, replay_events, validate_path, visit_returns};
use crate::Failure;
use crate::input::{BlockId, Input, LocalId};
use crate::ownership::check_flow_input;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instance {
    pub site: ResourceId,
    /// 该 Init 在本轨迹中的执行序号，从 1 开始。
    pub occurrence: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    Move,
    Own {
        argument: usize,
    },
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

/// 保存已通过整图所有权检查的不可变输入。每次重放独立计算实例和义务。
pub struct Replay<'a> {
    input: &'a Input,
}

impl<'a> Replay<'a> {
    pub fn new(input: &'a Input) -> Result<Self, Failure> {
        check_flow_input(input)?;
        Ok(Self { input })
    }

    pub fn replay(&self, path: &[BlockId]) -> Result<Vec<Event>, Failure> {
        validate_path(self.input, path)?;
        let mut state = TraceState::default();
        let mut visits = vec![0; self.input.blocks.len()];
        for (step, &id) in path.iter().enumerate() {
            check_effects(self.input, &self.input.blocks[id])?;
            visits[id] += 1;
            state.visit(self.input, step, id, visits[id])?;
        }
        Ok(state.finish(self.input, path))
    }

    pub fn verify(&self, path: &[BlockId], candidate: &[Event]) -> Result<(), Failure> {
        if self.replay(path)? != candidate {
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
    let order = crate::graph::dag_order(input)?;
    crate::ownership::check_dag(input, &order)?;
    let mut traces = BTreeMap::new();
    visit_returns(
        input,
        &order,
        TraceState::default(),
        |step, id, state| state.visit(input, step, id, 1),
        |path, state| {
            let events = state.finish(input, &path);
            traces.insert(path, events);
            Ok(())
        },
    )?;
    Ok(traces)
}

#[derive(Clone, Default)]
struct TraceState {
    owners: BTreeMap<LocalId, Instance>,
    events: Vec<Event>,
}

impl TraceState {
    fn visit(
        &mut self,
        input: &Input,
        step: usize,
        id: BlockId,
        occurrence: usize,
    ) -> Result<(), Failure> {
        replay_events(
            input,
            id,
            &mut self.owners,
            |site| Instance { site, occurrence },
            |statement, disposition, owner, instance| {
                self.events.push(Event {
                    step,
                    statement,
                    owner,
                    instance,
                    disposition,
                });
            },
        )
    }

    fn finish(mut self, input: &Input, path: &[BlockId]) -> Vec<Event> {
        let step = path.len() - 1;
        let statement = input.blocks[path[step]].statements.len();
        for (owner, instance) in self.owners.into_iter().rev() {
            self.events.push(Event {
                step,
                statement,
                owner,
                instance,
                disposition: Disposition::Return,
            });
        }
        self.events
    }
}

/// 同一实例的交付地点、所在轮次、持有者及动作次序都必须与候选一致。
pub fn verify(input: &Input, path: &[BlockId], candidate: &[Event]) -> Result<(), Failure> {
    Replay::new(input)?.verify(path, candidate)
}
