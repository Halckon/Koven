//! 循环中的报告次序（SPEC-0978）。前端只用循环前的状态检查一次循环体；循环体没有错误时，循环体中
//! 移出、在循环头仍活跃的值报在移出处。内核的不动点把回边并入循环头，判定相同，但首错会落在更早的
//! 使用处。没有静音循环时只重选拒绝的位置，不改变是否拒绝。
use super::slots::Availability;
use super::visit_block;
use super::{EvaluationOrder, FlowEvent, FlowPass, FlowState, Rejection, merge, transfer_block};
use crate::Failure;
use crate::graph::{back_edges, flow_entries};
use crate::input::{BlockId, Input, LocalId, Op, Span};
use std::collections::VecDeque;

/// 不动点首错 `first` 存在时，返回前端会报告的位置：首轮（循环头与循环体忽略回边，循环之后见一轮
/// 循环体中的移出，SPEC-1004）有拒绝时取其中区间最前者；
/// 否则拒绝只来自回边，取被拒绝的值在循环体内的移出处，找不到时保留 `first`。另返回所选拒绝是否
/// 来自首轮（没有循环时为 true，SPEC-1012）。
///
/// `quiet` 是条件或循环体另有拒绝的循环头：前端的循环有错误时不做
/// 该循环的回边检查（SPEC-0996），只经由这些循环造成的不可用不报，除非其中体内无错的内层循环在
/// 循环头已见到该值不可用（前端的内层回边检查同样报此前的移出）；全部不报时返回 None。
pub(super) fn reorder(
    input: &Input,
    first: Option<Rejection>,
    quiet: &[BlockId],
    bodies: &[(BlockId, BlockId)],
    witnesses: &[(BlockId, Rejection)],
    replacements: &[(Span, Span)],
) -> Result<(Option<Rejection>, bool), Failure> {
    // 静音循环的条件若会重新初始化某槽，原不动点无错也须保留首轮移出后的正常出口。
    if first.is_none() && (quiet.is_empty() || bodies.is_empty()) {
        return Ok((None, false));
    }
    let back = back_edges(input);
    if back.is_empty() {
        return Ok((first, first.is_some()));
    }
    let predecessors = predecessors(input);
    let loops: Vec<(BlockId, Vec<bool>)> = back
        .iter()
        .map(|&(source, header)| (header, natural_loop(&predecessors, source, header)))
        .collect();
    // 同一循环头的全部自然循环（有 continue 时不止一条回边）合成该循环的体。
    let region = |header: BlockId| -> Vec<bool> {
        let mut inside = vec![false; input.blocks.len()];
        for (_, natural) in loops.iter().filter(|(h, _)| *h == header) {
            for (b, &x) in natural.iter().enumerate() {
                inside[b] |= x;
            }
        }
        inside
    };
    let quiet_exits = quiet_exits(input, quiet, bodies, &predecessors);
    let entries = round_entries(input, &back, &region, bodies, &quiet_exits)?;
    // 首轮检查，同时记下各块内的移出（语句序号、值、位置）。
    let mut round = EvaluationOrder::new(input, replacements);
    let mut moves: Vec<Vec<(usize, LocalId, Span)>> = vec![Vec::new(); input.blocks.len()];
    for (id, entry) in entries.iter().enumerate() {
        let Some(entry) = entry else { continue };
        let mut state = entry.clone();
        visit_block(
            input,
            &input.blocks[id],
            &mut state,
            FlowPass::Check,
            |index, event| match event {
                FlowEvent::Rejected(error) => round.report(&input.blocks[id], index, error),
                FlowEvent::Moved(local, span) => moves[id].push((index, local, span)),
                FlowEvent::Forget(_) => {}
            },
        )?;
    }
    if let Some(first) = round.finish() {
        return Ok((Some(first), true));
    }
    // 不动点中的拒绝连同所在块。只在静音循环禁用回边；其他循环仍迭代直至收敛。
    let mut rejected = Vec::new();
    let fixpoint = if quiet_exits.is_empty() {
        flow_entries(
            input,
            FlowState::entry(input),
            |id, state| transfer_block(input, &input.blocks[id], state, None).map(|_| ()),
            merge,
        )?
    } else {
        let quiet_back: Vec<_> = back
            .iter()
            .copied()
            .filter(|(_, to)| quiet_exits.iter().any(|(header, _)| header == to))
            .collect();
        round_entries(input, &quiet_back, &region, bodies, &quiet_exits)?
    };
    for (id, entry) in fixpoint.iter().enumerate() {
        let Some(entry) = entry else { continue };
        let mut state = entry.clone();
        transfer_block(
            input,
            &input.blocks[id],
            &mut state,
            Some(&mut |_, error| rejected.push((id, error))),
        )?;
    }
    let first = if quiet_exits.is_empty() {
        first
    } else {
        rejected.iter().map(|&(_, rejection)| rejection).min()
    };
    // 因不可用被拒绝的值，改报在包含该使用的循环（自然循环）内、会回到循环头的移出处：跳出循环的
    // 路径不在自然循环内，同块内随后重新赋值的移出不计；跨块的重新赋值不再细分。码沿用被拒绝的那次
    // 使用；多个候选按（移出处，使用处）取最前，保持确定。
    let mut dropped = false;
    let mut kept = Vec::new();
    let mut moved = Vec::new();
    let witnesses = if quiet_exits.is_empty() {
        &[][..]
    } else {
        witnesses
    };
    for ((block, rejection), witness) in rejected
        .into_iter()
        .map(|r| (r, false))
        .chain(witnesses.iter().copied().map(|r| (r, true)))
    {
        let (at, local, code, conflict) = rejection;
        if !matches!(code, "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE") {
            kept.push(rejection);
            continue;
        }
        // 循环头首轮为空的值（循环体内声明的临时值）在循环头不活跃，前端不报；其连带拒绝不映射。
        let through: Vec<&(BlockId, Vec<bool>)> = loops
            .iter()
            .filter(|(header, inside)| {
                inside[block]
                    && entries[*header]
                        .as_ref()
                        .is_some_and(|entry| entry.values[local] != Availability::Empty)
            })
            .collect();
        let silenced: Vec<BlockId> = through
            .iter()
            .map(|(header, _)| *header)
            .filter(|header| quiet.contains(header))
            .collect();
        // 移出处的候选范围：不安静的经由循环；安静循环内有体内无错、循环头首轮已见该值不可用的内层
        // 循环时，连同该安静循环。
        let rescued = silenced.iter().any(|&header| {
            let inside = region(header);
            loops.iter().any(|&(inner, _)| {
                inner != header
                    && inside[inner]
                    && !quiet.contains(&inner)
                    && entries[inner]
                        .as_ref()
                        .is_some_and(|entry| entry.values[local] != Availability::Present)
            })
        });
        // 原不动点只能为内层循环首轮已经观察到的移出定位，不能恢复外层的下一轮读取。
        if witness && !rescued {
            continue;
        }
        let searched: Vec<&Vec<bool>> = through
            .iter()
            .filter(|(header, _)| rescued || !quiet.contains(header))
            .map(|(_, inside)| inside)
            .collect();
        let site = searched
            .iter()
            .flat_map(|inside| (0..input.blocks.len()).filter(|&b| inside[b]))
            .flat_map(|b| {
                moves[b]
                    .iter()
                    .filter(move |&&(index, l, _)| l == local && !reinitialized(input, b, index, l))
                    .map(|&(_, _, span)| span)
            })
            .min();
        match site {
            Some(site) => moved.push((site, at, (site, local, code, conflict))),
            // 经由安静循环而找不到前端会报的移出处：只来自该循环的回边，前端不报。
            None if !silenced.is_empty() => dropped = true,
            None => kept.push(rejection),
        }
    }
    let moved = moved
        .into_iter()
        .min_by_key(|&(site, at, _)| (site, at))
        .map(|(.., rejection)| rejection);
    if moved.is_some() {
        return Ok((moved, false));
    }
    // 没有丢弃时与原先相同，保留不动点首错；有丢弃时取余下拒绝中区间最前者。
    if !dropped {
        return Ok((first, false));
    }
    Ok((kept.into_iter().min(), false))
}

fn quiet_exits(
    input: &Input,
    quiet: &[BlockId],
    bodies: &[(BlockId, BlockId)],
    predecessors: &[Vec<BlockId>],
) -> Vec<(BlockId, Option<BlockId>)> {
    // 已登记的循环体有唯一的条件末块前驱；它通往循环体以外的边才是正常耗尽。
    // 静音循环只检查首轮，落尾和 continue 不能把移出再次送到条件中的提前退出。
    bodies
        .iter()
        .filter(|(header, _)| quiet.contains(header))
        .filter_map(|&(header, body)| {
            let [condition] = predecessors.get(body)?.as_slice() else {
                return None;
            };
            let exit = input.blocks[*condition]
                .edge
                .successors()
                .find(|&to| to != body);
            Some((header, exit))
        })
        .collect()
}

/// 两槽都为 Maybe 时改用具体状态。只改写静音回边，保留首次进入、break 和其他循环。
pub(super) fn recovery_successor(
    input: &Input,
    quiet: &[BlockId],
    bodies: &[(BlockId, BlockId)],
) -> impl Fn(BlockId, BlockId) -> Option<BlockId> {
    let (back, exits) = if quiet.is_empty() || bodies.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        (
            back_edges(input),
            quiet_exits(input, quiet, bodies, &predecessors(input)),
        )
    };
    move |from, to| {
        if back.contains(&(from, to))
            && let Some((_, exit)) = exits.iter().find(|(header, _)| *header == to)
        {
            return *exit;
        }
        Some(to)
    }
}

/// 前端视角的首轮入口（SPEC-1004）：循环头与循环体按忽略回边的状态；回边不回到循环头，而把回边源的
/// 出状态经循环头的转移送往循环头在循环区域之外的后继（循环出口）。前端的循环出口状态是循环前状态
/// 并上循环体走一遍后的状态，循环之后的代码与随后的循环因此看到一轮循环体中的移出。
///
/// 登记了循环体入口的循环（`bodies`，SPEC-1006），回边状态经循环头到循环体入口之间的全部条件块
/// 送往出口（`while (c && d)` 的条件为假出口不是循环头的直接后继）；`loop` 的条件为空，不经条件
/// 出口。未登记的循环只经循环头一块。静音循环的 `quiet_exits` 直接给出正常出口，跳过条件重算。
fn round_entries(
    input: &Input,
    back: &[(BlockId, BlockId)],
    region: &impl Fn(BlockId) -> Vec<bool>,
    bodies: &[(BlockId, BlockId)],
    quiet_exits: &[(BlockId, Option<BlockId>)],
) -> Result<Vec<Option<FlowState>>, Failure> {
    let mut incoming: Vec<Option<FlowState>> = vec![None; input.blocks.len()];
    let mut queued = vec![false; input.blocks.len()];
    let mut pending = VecDeque::new();
    incoming[input.entry] = Some(FlowState::entry(input));
    queued[input.entry] = true;
    pending.push_back(input.entry);
    while let Some(id) = pending.pop_front() {
        queued[id] = false;
        let mut state = incoming[id].clone().expect("只有已收到入口状态的块才入队");
        transfer_block(input, &input.blocks[id], &mut state, None)?;
        let mut out = Vec::new();
        for successor in input.blocks[id].edge.successors() {
            if !back.contains(&(id, successor)) {
                out.push((successor, state.clone()));
                continue;
            }
            if let Some((_, exit)) = quiet_exits.iter().find(|(header, _)| *header == successor) {
                if let Some(exit) = exit {
                    out.push((*exit, state.clone()));
                }
                continue;
            }
            let inside = region(successor);
            let body = bodies
                .iter()
                .find(|&&(header, _)| header == successor)
                .map(|&(_, body)| body);
            out.extend(condition_exits(
                input,
                successor,
                state.clone(),
                &inside,
                body,
            )?);
        }
        for (to, state) in out {
            if merge(&mut incoming[to], &state) && !queued[to] {
                queued[to] = true;
                pending.push_back(to);
            }
        }
    }
    Ok(incoming)
}

/// 回边状态 `again` 从循环头 `header` 求值循环条件后到达的出口及其状态。`body` 为循环体入口时，条件
/// 是循环区域内、不经循环体入口可从循环头到达的块，在其中合流求值；为 None 时条件只有循环头一块。
fn condition_exits(
    input: &Input,
    header: BlockId,
    again: FlowState,
    inside: &[bool],
    body: Option<BlockId>,
) -> Result<Vec<(BlockId, FlowState)>, Failure> {
    let mut incoming: Vec<Option<FlowState>> = vec![None; input.blocks.len()];
    let mut queued = vec![false; input.blocks.len()];
    let mut pending = VecDeque::from([header]);
    incoming[header] = Some(again);
    queued[header] = true;
    let mut exits = Vec::new();
    while let Some(id) = pending.pop_front() {
        queued[id] = false;
        let mut state = incoming[id].clone().expect("只有已收到状态的条件块才入队");
        transfer_block(input, &input.blocks[id], &mut state, None)?;
        for successor in input.blocks[id].edge.successors() {
            if !inside[successor] {
                exits.push((successor, state.clone()));
            } else if body.is_some_and(|body| successor != body && successor != header)
                && merge(&mut incoming[successor], &state)
                && !queued[successor]
            {
                queued[successor] = true;
                pending.push_back(successor);
            }
        }
    }
    Ok(exits)
}

/// 块 `block` 中第 `index` 条语句之后是否有语句重新初始化 `local`。
fn reinitialized(input: &Input, block: BlockId, index: usize, local: LocalId) -> bool {
    input.blocks[block].statements[index + 1..]
        .iter()
        .any(|stmt| match stmt.op {
            Op::Init(to) | Op::ReplaceFresh(to) => to == local,
            Op::ReplaceFrom { to, .. } | Op::Transfer { to, .. } | Op::BindOwn { to, .. } => {
                to == local
            }
            _ => false,
        })
}

/// 各块的前驱表。
fn predecessors(input: &Input) -> Vec<Vec<BlockId>> {
    let mut table = vec![Vec::new(); input.blocks.len()];
    for (id, block) in input.blocks.iter().enumerate() {
        for successor in block.edge.successors() {
            table[successor].push(id);
        }
    }
    table
}

/// 回边 `source → header` 的自然循环：循环头加上不经过循环头即可到达 `source` 的块。
fn natural_loop(predecessors: &[Vec<BlockId>], source: BlockId, header: BlockId) -> Vec<bool> {
    let mut inside = vec![false; predecessors.len()];
    inside[header] = true;
    let mut pending = vec![source];
    while let Some(block) = pending.pop() {
        if !inside[block] {
            inside[block] = true;
            pending.extend(&predecessors[block]);
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::super::{check_flow, check_flow_in_loop_order, check_flow_in_loop_order_with_round};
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
                element: None,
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
                let ordered = check_flow_in_loop_order(&input, &[], &[]);
                let plain = check_flow(input);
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
        assert_eq!(
            rejected_at(check_flow_in_loop_order(&input, &[], &[])),
            Some(31)
        );
        // 循环体 `take@20; read@30`：首轮 read 已失败，不再报更早的回边上的 take。
        let input = looped(&[Take, Read], &[]);
        assert_eq!(rejected_at(check_flow(input.clone())), Some(21));
        assert_eq!(
            rejected_at(check_flow_in_loop_order(&input, &[], &[])),
            Some(31)
        );
        // 同块内 `take@20; init@30; take@40`：只有最后一次移出回到循环头。
        let input = looped(&[Take, Step::Init, Read, Take], &[]);
        assert_eq!(
            rejected_at(check_flow_in_loop_order(&input, &[], &[])),
            Some(51)
        );
        // 每轮重新初始化：双方接受。
        let input = looped(&[Read, Take, Step::Init], &[]);
        assert_eq!(
            rejected_at(check_flow_in_loop_order(&input, &[], &[])),
            None
        );
    }

    #[test]
    fn the_round_flag_tells_first_round_rejections_from_back_edge_ones() {
        use Step::{Read, Take};
        // SPEC-1012：首轮已失败（`take@20; read@30`）为 true；只经回边失败、改报在移出处（`read@20;
        // take@30`）为 false；没有拒绝时为 false。判定与 check_flow_in_loop_order 相同。
        let round = |input: Input| {
            let (verdict, first_round) = check_flow_in_loop_order_with_round(&input, &[], &[]);
            (rejected_at(verdict), first_round)
        };
        assert_eq!(round(looped(&[Take, Read], &[])), (Some(31), true));
        assert_eq!(round(looped(&[Read, Take], &[])), (Some(31), false));
        assert_eq!(round(looped(&[Read, Take, Step::Init], &[])), (None, false));
    }

    #[test]
    fn quiet_condition_does_not_replay_an_early_exit_but_keeps_the_normal_exit() {
        use Step::{Read, Take};
        let mut input = looped(&[Take], &[]);
        // 条件提前退出时读取，另一路总是进入循环体。
        input.blocks[1].edge = Edge::Branch(4, 5);
        input.blocks.push(Block {
            statements: vec![statement(Read, 10)],
            edge: Edge::Return,
            span: input.blocks[1].span,
        });
        input.blocks.push(Block {
            statements: vec![],
            edge: Edge::Goto(2),
            span: input.blocks[1].span,
        });
        let at = |input: &Input, quiet: &[usize]| {
            rejected_at(check_flow_in_loop_order(input, quiet, &[(1, 2)]))
        };
        assert_eq!(at(&input, &[1]), None);
        assert_eq!(at(&input, &[]), Some(11));
        // 改为条件也可正常失配，循环后仍须看到一轮体内的移出。
        input.blocks[5].edge = Edge::Branch(2, 3);
        input.blocks[3].statements.push(statement(Read, 40));
        assert_eq!(at(&input, &[1]), Some(41));
    }

    #[test]
    fn quiet_body_early_return_does_not_read_a_previous_iterations_move() {
        use Step::{Read, Take};
        let mut input = looped(&[Take], &[Read]);
        // 体内一臂直接读取并返回，另一臂移出并继续下一轮。
        input.blocks[1].edge = Edge::Goto(2);
        input.blocks.push(input.blocks[2].clone());
        input.blocks[2].statements.clear();
        input.blocks[2].edge = Edge::Branch(3, 4);
        let at = |quiet: &[usize]| rejected_at(check_flow_in_loop_order(&input, quiet, &[(1, 2)]));
        assert_eq!(at(&[1]), None);
        assert_eq!(at(&[]), Some(21));
    }

    #[test]
    fn an_active_nested_loop_still_observes_the_prior_move_in_a_quiet_loop() {
        let mut input = looped(&[Step::Take], &[]);
        // 内层循环头 4 首轮已见到体内的移出，外层静音不能掩盖此见证。
        input.blocks[2].edge = Edge::Goto(4);
        let span = input.blocks[1].span;
        for edge in [Edge::Branch(5, 6), Edge::Goto(4), Edge::Goto(1)] {
            input.blocks.push(Block {
                statements: Vec::new(),
                edge,
                span,
            });
        }
        let at = |quiet: &[usize]| {
            rejected_at(check_flow_in_loop_order(&input, quiet, &[(1, 2), (4, 5)]))
        };
        assert_eq!(at(&[1]), Some(21));
        assert_eq!(at(&[1, 4]), None);
    }

    #[test]
    fn a_quiet_loop_reports_no_back_edge_rejection() {
        use Step::{Read, Take};
        // SPEC-0996：循环头为块 1 的循环体内另有输入报了拒绝，回边造成的不可用不报；只有它时接受。
        let input = looped(&[Read, Take], &[]);
        let at = |input: &Input, quiet: &[usize]| {
            rejected_at(check_flow_in_loop_order(input, quiet, &[]))
        };
        assert_eq!(at(&input, &[1]), None);
        // 不是这个循环的头（入口块 0、循环体块 2、出口块 3）：照常报在移出处。
        assert_eq!(at(&input, &[0]), Some(31));
        assert_eq!(at(&input, &[2]), Some(31));
        assert_eq!(at(&input, &[3]), Some(31));
        // 复用同一张图，前一次查询对回边的选择不能留在下一次判定中。
        assert_eq!(at(&input, &[1]), None);
        // 首轮已有的拒绝照常报。
        assert_eq!(at(&looped(&[Take, Read], &[]), &[1]), Some(31));
        // 循环后的使用不经回边映射，照常报在使用处；循环体内的回边拒绝不报。
        assert_eq!(at(&looped(&[Take], &[Read]), &[1]), Some(31));
    }
}

#[cfg(kani)]
#[path = "loop_order_kani.rs"]
mod loop_order_kani;
