//! 循环中的报告次序（SPEC-0978）。前端只用循环前的状态检查一次循环体；循环体没有错误时，循环体中
//! 移出、在循环头仍活跃的值报在移出处。内核的不动点把回边并入循环头，判定相同，但首错会落在更早的
//! 使用处。这里只重选拒绝的位置，不改变是否拒绝。
use super::slots::Availability;
use super::{FlowEvent, FlowPass, FlowState, Rejection, keep_first, merge, transfer_block};
use super::{inspect_flow, visit_block};
use crate::Failure;
use crate::graph::{back_edges, first_round_entries};
use crate::input::{BlockId, Input, LocalId, Span};

/// 不动点首错 `first` 存在时，返回前端会报告的位置：首轮（忽略回边）有拒绝时取其中区间最前者；
/// 否则拒绝只来自回边，取被拒绝的值在循环体内的移出处，找不到时保留 `first`。
pub(super) fn reorder(
    input: &Input,
    first: Option<Rejection>,
) -> Result<Option<Rejection>, Failure> {
    let Some(first) = first else {
        return Ok(None);
    };
    let back = back_edges(input);
    if back.is_empty() {
        return Ok(Some(first));
    }
    let entries = first_round_entries(
        input,
        FlowState::entry(input),
        |id, state| transfer_block(input, &input.blocks[id], state, None).map(|_| ()),
        merge,
        &back,
    )?;
    // 首轮检查，同时记下各块内的移出处与出口状态。
    let mut round = None;
    let mut moves: Vec<Vec<(LocalId, Span)>> = vec![Vec::new(); input.blocks.len()];
    let mut exits: Vec<Option<FlowState>> = vec![None; input.blocks.len()];
    for (id, entry) in entries.iter().enumerate() {
        let Some(entry) = entry else { continue };
        let mut state = entry.clone();
        let mut report = keep_first(&mut round);
        visit_block(
            input,
            &input.blocks[id],
            &mut state,
            FlowPass::Check,
            |index, event| match event {
                FlowEvent::Rejected(error) => report(index, error),
                FlowEvent::Moved(local, span) => moves[id].push((local, span)),
                FlowEvent::Forget(_) => {}
            },
        )?;
        exits[id] = Some(state);
    }
    if round.is_some() {
        return Ok(round);
    }
    // 循环体（自然循环）内、保持到所在块出口的移出，按值取区间最前者。跳出循环的路径不在自然循环内；
    // 同块内随后重新赋值的移出不会回到循环头。跨块的重新赋值不再细分。
    let mut sites: Vec<Option<Span>> = vec![None; input.locals.len()];
    for &(source, header) in &back {
        for block in natural_loop(input, source, header) {
            let Some(exit) = &exits[block] else { continue };
            for &(local, span) in &moves[block] {
                if exit.values[local] != Availability::Present {
                    sites[local] = Some(sites[local].map_or(span, |site: Span| site.min(span)));
                }
            }
        }
    }
    // 不动点中因不可用被拒绝的值，改报在其移出处；前端对每个这样的值都在移出处报告。
    let mut all = Vec::new();
    inspect_flow(input, |block, state| {
        transfer_block(input, block, state, Some(&mut |_, error| all.push(error)))
    })?;
    // 码沿用被拒绝的那次使用；多个候选按（移出处，使用处）取最前，保持确定。
    let moved = all
        .into_iter()
        .filter(|(_, _, code, _)| matches!(*code, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE"))
        .filter_map(|rejection| sites[rejection.1].map(|site| (site, rejection)))
        .min_by_key(|&(site, (at, ..))| (site, at))
        .map(|(site, (_, local, code, conflict))| (site, local, code, conflict));
    Ok(Some(moved.unwrap_or(first)))
}

/// 回边 `source → header` 的自然循环：循环头加上不经过循环头即可到达 `source` 的块。
fn natural_loop(input: &Input, source: BlockId, header: BlockId) -> Vec<BlockId> {
    let mut inside = vec![false; input.blocks.len()];
    inside[header] = true;
    let mut pending = vec![source];
    while let Some(block) = pending.pop() {
        if inside[block] {
            continue;
        }
        inside[block] = true;
        pending.extend(
            (0..input.blocks.len())
                .filter(|&p| input.blocks[p].edge.successors().any(|s| s == block)),
        );
    }
    (0..input.blocks.len()).filter(|&b| inside[b]).collect()
}

#[cfg(test)]
mod tests {
    use super::super::{check_flow, check_flow_in_loop_order};
    use crate::Failure;
    use crate::input::{
        Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
    };

    #[derive(Clone, Copy)]
    enum Step {
        Read,
        Take,
        Init,
    }

    fn statement(step: Step, at: usize) -> Statement {
        let span = Span {
            start: at,
            end: at + 2,
        };
        let call = |callee| Op::CallUnit {
            callee,
            reserved_receiver: false,
            arguments: vec![Argument {
                local: 0,
                span: Span {
                    start: at + 1,
                    end: at + 2,
                },
                field: None,
                receiver: false,
                name: None,
            }],
        };
        let op = match step {
            Step::Read => call(0),
            Step::Take => call(1),
            Step::Init => Op::Init(0),
        };
        Statement { op, span }
    }

    /// 入口初始化槽 0，循环头可退出或执行循环体后回到循环头。各步按出现顺序占用递增的源码位置，
    /// 循环体在出口之前。
    fn looped(body: &[Step], exit: &[Step]) -> Input {
        let mut at = 10;
        let mut place = |steps: &[Step]| -> Vec<Statement> {
            steps
                .iter()
                .map(|&step| {
                    at += 10;
                    statement(step, at)
                })
                .collect()
        };
        let body = place(body);
        let exit = place(exit);
        let block = |statements, edge| Block {
            statements,
            edge,
            span: Span { start: 0, end: 1 },
        };
        Input {
            source_len: 200,
            types: vec![TypeClass::LexicalResource],
            locals: vec![Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            }],
            callees: [Mode::Shared, Mode::Own]
                .map(|mode| vec![Parameter { ty: 0, mode }])
                .to_vec(),
            entry: 0,
            blocks: vec![
                block(vec![statement(Step::Init, 5)], Edge::Goto(1)),
                block(Vec::new(), Edge::Branch(2, 3)),
                block(body, Edge::Goto(1)),
                block(exit, Edge::Return),
            ],
        }
    }

    fn rejected_at(result: Result<(), Failure>) -> Option<usize> {
        match result {
            Ok(()) => None,
            Err(Failure::Reject { span, .. }) => Some(span.start),
            Err(other) => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_verdict_is_the_same_as_check_flow() {
        // 只重选位置：循环体至多三步、出口至多一步的全部组合上，是否拒绝与失败种类都与 check_flow 相同。
        let steps = [Step::Read, Step::Take, Step::Init];
        let mut sequences: Vec<Vec<Step>> = vec![Vec::new()];
        for _ in 0..3 {
            let longer: Vec<Vec<Step>> = sequences
                .iter()
                .filter(|s| s.len() == sequences.last().map_or(0, Vec::len))
                .flat_map(|s| {
                    steps
                        .iter()
                        .map(move |&step| [s.clone(), vec![step]].concat())
                })
                .collect();
            sequences.extend(longer);
        }
        let mut compared = 0;
        for body in &sequences {
            for exit in sequences.iter().filter(|s| s.len() <= 1) {
                let input = looped(body, exit);
                let plain = check_flow(input.clone());
                let ordered = check_flow_in_loop_order(input);
                let kind = |r: &Result<(), Failure>| match r {
                    Ok(()) => "accept".to_string(),
                    Err(Failure::Reject { .. }) => "reject".to_string(),
                    Err(other) => format!("{other:?}"),
                };
                assert_eq!(kind(&plain), kind(&ordered));
                compared += 1;
            }
        }
        assert_eq!(compared, 40 * 4);
    }

    #[test]
    fn a_back_edge_rejection_moves_to_the_move_in_the_body() {
        use Step::{Read, Take};
        // 循环体 `read@20; take@30`：首轮无错，回边使 read 失败；前端报在移出处。
        let input = looped(&[Read, Take], &[]);
        assert_eq!(rejected_at(check_flow(input.clone())), Some(21));
        assert_eq!(rejected_at(check_flow_in_loop_order(input)), Some(31));
        // 循环体 `take@20; read@30`：首轮 read 已失败，不再报更早的回边上的 take。
        let input = looped(&[Take, Read], &[]);
        assert_eq!(rejected_at(check_flow(input.clone())), Some(21));
        assert_eq!(rejected_at(check_flow_in_loop_order(input)), Some(31));
        // 每轮重新初始化：双方接受。
        let input = looped(&[Read, Take, Step::Init], &[]);
        assert_eq!(rejected_at(check_flow_in_loop_order(input)), None);
    }
}
