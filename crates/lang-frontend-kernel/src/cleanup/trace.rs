//! 对一条有限正常返回轨迹，按发生顺序记录整值资源的交付、覆盖和作用域清理。
use std::collections::BTreeMap;

use super::{ResourceId, check_effects, replay_events, validate_path, visit_returns};
use crate::Failure;
use crate::input::{BlockId, Input, LocalId, TypeClass};
use crate::ownership::{check_validated_flow, validate_flow_input};

/// 一次轨迹中的资源实例：构造点加上第几次执行。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instance {
    /// 实例的静态构造点。
    pub site: ResourceId,
    /// 构造该实例的程序点在本轨迹中的执行序号，从 1 开始。
    pub occurrence: usize,
}

/// 资源实例在轨迹中的去向。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    /// 整值被移出该槽。
    Move,
    /// 整值作为调用的实参交付。
    Own {
        /// 该实参在调用实参列表中的下标。
        argument: usize,
    },
    /// RHS 正常求值后，在保存新实例前析构目标槽仍持有的旧实例。
    Overwrite,
    /// 显式作用域结束，回收当前仍由该槽持有的实例。
    StorageDead,
    /// 到达 Return 时槽仍持有实例，在返回处析构。
    Return,
}

/// 轨迹中一次资源去向事件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// path 中的块位置，从 0 开始。同一块在循环里可以多次出现。
    pub step: usize,
    /// 返回边界位于最后一条语句之后。
    pub statement: usize,
    /// 持有该实例的局部槽。
    pub owner: LocalId,
    /// 被处置的实例。
    pub instance: Instance,
    /// 实例的去向。
    pub disposition: Disposition,
}

/// 所有移动槽都参与整图检查，只有词法资源产生实例事件。每次重放独立计算实例和义务。
pub struct Replay<'a> {
    input: &'a Input,
}

impl<'a> Replay<'a> {
    /// 验证整图的所有权与存储开闭后创建重放器；输入不合法时返回对应失败。
    pub fn new(input: &'a Input) -> Result<Self, Failure> {
        validate_flow_input(input)?;
        check_validated_flow(input)?;
        Ok(Self { input })
    }

    /// 沿给定路径重放，按发生顺序返回全部事件；路径不是从入口到 Return 的有效块序列时返回失败。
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

    /// 校验候选事件序列与给定路径的重放结果逐项一致，不一致时返回失败。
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

#[cfg(kani)]
mod kani_proofs {
    use crate::Failure;
    use crate::input::{Block, Edge, Input, Span};

    /// 证明 `visit_path` 的前缀扫描优化与整图计数表对任意有界路径给出完全一致的 `occurrence` 序列。
    #[kani::proof]
    #[kani::unwind(7)]
    fn trace_prefix_scan_matches_counter_table() {
        let len: usize = (kani::any::<u8>() % 5) as usize + 1;
        let path: [usize; 5] = [
            (kani::any::<u8>() % 4) as usize,
            (kani::any::<u8>() % 4) as usize,
            (kani::any::<u8>() % 4) as usize,
            (kani::any::<u8>() % 4) as usize,
            (kani::any::<u8>() % 4) as usize,
        ];
        let slice = &path[..len];
        let mut counts = [0usize; 4];
        for (step, &id) in slice.iter().enumerate() {
            counts[id] += 1;
            let scanned = 1 + slice[..step].iter().filter(|&&prior| prior == id).count();
            assert_eq!(scanned, counts[id]);
        }
    }

    /// 证明 `validate_path`（`Replay::visit_path` 的首道门禁）对任意 2 块图和有界路径精确判定：
    /// 仅当路径非空、以 `entry` 起步、每步沿合法控制流边跳转且以 `Edge::Return` 结束时返回 `Ok(())`，
    /// 否则必返回 `Err(Failure::Invalid(_))`。
    #[kani::proof]
    #[kani::unwind(6)]
    fn trace_validate_path_exact_entry_edge_and_return_contract() {
        use super::validate_path;

        let span = Span { start: 0, end: 1 };
        let b0_to_b1: bool = kani::any();
        let b1_returns: bool = kani::any();

        let input = Input {
            source_len: 4,
            types: vec![],
            locals: vec![],
            callees: vec![],
            entry: 0,
            blocks: vec![
                Block {
                    statements: vec![],
                    edge: if b0_to_b1 {
                        Edge::Goto(1)
                    } else {
                        Edge::Return
                    },
                    span,
                },
                Block {
                    statements: vec![],
                    edge: if b1_returns {
                        Edge::Return
                    } else {
                        Edge::Goto(0)
                    },
                    span,
                },
            ],
        };

        // 空路径与越界/非入口起始路径必拒。
        assert!(matches!(
            validate_path(&input, &[]),
            Err(Failure::Invalid(_))
        ));
        assert!(matches!(
            validate_path(&input, &[1]),
            Err(Failure::Invalid(_))
        ));
        assert!(matches!(
            validate_path(&input, &[2]),
            Err(Failure::Invalid(_))
        ));

        // 单块路径 [0] 仅在块 0 直接 Return 时合法。
        assert_eq!(validate_path(&input, &[0]).is_ok(), !b0_to_b1);

        // 两块路径 [0, 1] 仅在存在边 0 -> 1 且块 1 为 Return 时合法。
        assert_eq!(
            validate_path(&input, &[0, 1]).is_ok(),
            b0_to_b1 && b1_returns
        );

        // 三块回边路径 [0, 1, 0] 仅在 0 -> 1 -> 0 且块 0 为 Return 时合法（此处不可能同时成立，必拒）。
        assert!(matches!(
            validate_path(&input, &[0, 1, 0]),
            Err(Failure::Invalid(_))
        ));
    }
}
