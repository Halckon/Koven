//! 对一条有限正常返回轨迹，记录整值资源每次构造后的交付及返回处的本地清理义务。
use std::collections::BTreeMap;

use super::{ResourceId, check_effects, replay_with_handoffs, validate_path};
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
    Own { argument: usize },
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
        events_on_path(self.input, path)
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

fn events_on_path(input: &Input, path: &[BlockId]) -> Result<Vec<Event>, Failure> {
    let mut owners = BTreeMap::new();
    let mut visits = vec![0; input.blocks.len()];
    let mut events = Vec::new();
    for (step, &id) in path.iter().enumerate() {
        let block = &input.blocks[id];
        check_effects(input, block)?;
        visits[id] += 1;
        let occurrence = visits[id];
        replay_with_handoffs(
            input,
            id,
            &mut owners,
            |site| Instance { site, occurrence },
            |statement, argument, owner, instance| {
                let disposition =
                    argument.map_or(Disposition::Move, |argument| Disposition::Own { argument });
                events.push(Event {
                    step,
                    statement,
                    owner,
                    instance,
                    disposition,
                });
            },
        )?;
    }
    let step = path.len() - 1;
    let statement = input.blocks[path[step]].statements.len();
    for (owner, instance) in owners.into_iter().rev() {
        events.push(Event {
            step,
            statement,
            owner,
            instance,
            disposition: Disposition::Return,
        });
    }
    Ok(events)
}

/// 同一实例的交付地点、所在轮次、持有者及动作次序都必须与候选一致。
pub fn verify(input: &Input, path: &[BlockId], candidate: &[Event]) -> Result<(), Failure> {
    Replay::new(input)?.verify(path, candidate)
}
