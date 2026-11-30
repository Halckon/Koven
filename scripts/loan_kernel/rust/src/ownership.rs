//! 整值所有权分析。无环入口交付清理资格，工作列表入口只交付可用性判定。
use crate::Failure;
use crate::graph::Validated;
use crate::input::{Block, Input, LocalId, Op, Span};
use std::collections::VecDeque;

#[derive(Debug)]
pub struct Checked {
    graph: Validated,
}

impl Checked {
    pub fn graph(&self) -> &Validated {
        &self.graph
    }
}

/// 槽在所有到达路径上均为空、均有值，或仅部分路径有值。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Availability {
    Empty,
    Present,
    Maybe,
}

type Rejection = (Span, LocalId, &'static str, Option<Span>);

fn verdict(first: Option<Rejection>) -> Result<(), Failure> {
    match first {
        Some((span, local, code, conflict)) => Err(Failure::Reject {
            code,
            local,
            span,
            conflict,
        }),
        None => Ok(()),
    }
}

// None 仅用于计算状态，不对尚未收敛的入口发布诊断。
fn transfer_block(
    input: &Input,
    block: &Block,
    slots: &mut [Availability],
    mut first: Option<&mut Option<Rejection>>,
) -> Result<(), Failure> {
    let checking = first.is_some();
    let mut reject = |code, local, span, conflict| {
        if let Some(first) = first.as_deref_mut() {
            let diagnostic = (span, local, code, conflict);
            *first = Some(first.map_or(diagnostic, |previous| previous.min(diagnostic)));
        }
    };
    for stmt in &block.statements {
        if checking
            && let Op::Init(to) | Op::Transfer { to, .. } = stmt.op
            && slots[to] != Availability::Empty
        {
            return Err(Failure::Invalid("目标局部可能仍持有资源"));
        }
        if let Op::Move(from) | Op::Transfer { from, .. } = stmt.op
            && slots[from] != Availability::Present
        {
            reject("MOVE_UNAVAILABLE", from, stmt.span, None);
        }
        match &stmt.op {
            Op::CallUnit { callee, arguments } => crate::loan::check_call(
                &input.callees[*callee],
                arguments,
                &input.locals,
                slots,
                &mut reject,
            ),
            Op::Init(to) => slots[*to] = Availability::Present,
            Op::Move(from) => slots[*from] = Availability::Empty,
            Op::Transfer { from, to } => {
                slots[*to] = slots[*from];
                slots[*from] = Availability::Empty;
            }
        }
    }
    Ok(())
}

// 首次到达与全空状态不同。同一入口的一个槽至多再从确定状态增长到 Maybe。
fn merge(incoming: &mut Option<Vec<Availability>>, outgoing: &[Availability]) -> bool {
    let Some(previous) = incoming else {
        *incoming = Some(outgoing.to_vec());
        return true;
    };
    let mut changed = false;
    for (slot, new) in previous.iter_mut().zip(outgoing) {
        if *slot != *new && *slot != Availability::Maybe {
            *slot = Availability::Maybe;
            changed = true;
        }
    }
    changed
}

pub fn analyze(graph: Validated) -> Result<Checked, Failure> {
    let input = graph.input();
    let mut incoming = vec![None; input.blocks.len()];
    incoming[input.entry] = Some(vec![Availability::Empty; input.locals.len()]);
    let mut first = None;
    for &id in graph.order() {
        let mut slots = incoming[id].take().expect("可达块在拓扑遍历时已有入口状态");
        let block = &input.blocks[id];
        transfer_block(input, block, &mut slots, Some(&mut first))?;
        for successor in block.edge.successors() {
            merge(&mut incoming[successor], &slots);
        }
    }
    verdict(first)?;
    Ok(Checked { graph })
}

/// 核对所有可达操作的整值可用性，包括可达回边；成功不交付析构所需的动态资源身份。
pub fn check_flow(input: Input) -> Result<(), Failure> {
    check_flow_input(&input)
}

pub(crate) fn check_flow_input(input: &Input) -> Result<(), Failure> {
    crate::graph::validate_input(input)?;
    let mut incoming = vec![None; input.blocks.len()];
    incoming[input.entry] = Some(vec![Availability::Empty; input.locals.len()]);
    let mut pending = VecDeque::from([input.entry]);
    let mut queued = vec![false; input.blocks.len()];
    queued[input.entry] = true;
    while let Some(id) = pending.pop_front() {
        queued[id] = false;
        let mut slots = incoming[id].clone().expect("只有已收到入口状态的块才入队");
        let block = &input.blocks[id];
        transfer_block(input, block, &mut slots, None)?;
        for successor in block.edge.successors() {
            if merge(&mut incoming[successor], &slots) && !queued[successor] {
                queued[successor] = true;
                pending.push_back(successor);
            }
        }
    }

    let mut first = None;
    for (id, slots) in incoming.into_iter().enumerate() {
        if let Some(mut slots) = slots {
            transfer_block(input, &input.blocks[id], &mut slots, Some(&mut first))?;
        }
    }
    verdict(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::validate;
    use crate::input::{
        Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Span, Statement, TypeClass,
    };

    fn span(start: usize) -> Span {
        Span {
            start,
            end: start + 1,
        }
    }

    fn block(ops: &[(Op, usize)], edge: Edge) -> Block {
        Block {
            statements: ops
                .iter()
                .map(|(op, pos)| Statement {
                    op: op.clone(),
                    span: match op {
                        Op::CallUnit { arguments, .. } => Span {
                            start: *pos,
                            end: arguments.last().map_or(*pos + 1, |arg| arg.span.end + 1),
                        },
                        _ => span(*pos),
                    },
                })
                .collect(),
            edge,
            span: span(0),
        }
    }

    fn check(blocks: Vec<Block>) -> Result<Checked, Failure> {
        check_calls(blocks, &[], false)
    }

    fn call(callee: usize, args: &[(usize, usize)]) -> Op {
        Op::CallUnit {
            callee,
            arguments: args
                .iter()
                .map(|&(local, pos)| Argument {
                    local,
                    span: span(pos),
                })
                .collect(),
        }
    }

    fn check_calls(
        blocks: Vec<Block>,
        signatures: &[&[Mode]],
        mutable: bool,
    ) -> Result<Checked, Failure> {
        let graph = validate(Input {
            source_len: 100,
            types: vec![TypeClass::LexicalResource],
            locals: vec![Local { ty: 0, mutable }; 2],
            callees: signatures
                .iter()
                .map(|modes| {
                    modes
                        .iter()
                        .map(|&mode| Parameter { ty: 0, mode })
                        .collect()
                })
                .collect(),
            entry: 0,
            blocks,
        })?;
        analyze(graph)
    }

    #[test]
    fn simultaneous_borrows_allow_repeated_shared_and_independent_inout_then_release() {
        use Mode::{Inout, Own, Shared};
        let ops = [
            (Op::Init(0), 1),
            (Op::Init(1), 2),
            (call(0, &[(0, 15), (1, 16), (0, 17)]), 10),
            (call(1, &[(0, 25)]), 20),
            (call(2, &[(0, 35), (1, 36)]), 30),
            (Op::Init(0), 40),
            (Op::Init(1), 41),
        ];
        check_calls(
            vec![block(&ops, Edge::Return)],
            &[&[Shared, Inout, Shared], &[Inout], &[Own, Own]],
            true,
        )
        .unwrap();
    }

    #[test]
    fn conflicts_point_at_argument_and_earliest_overlapping_loan() {
        use Mode::{Inout, Own, Shared};
        for (modes, args, conflict) in [
            (
                vec![Shared, Shared, Inout],
                vec![(0, 11), (0, 12), (0, 19)],
                11,
            ),
            (vec![Shared, Own], vec![(0, 11), (0, 19)], 11),
            (vec![Inout, Own], vec![(0, 11), (0, 19)], 11),
            (vec![Inout, Shared], vec![(0, 11), (0, 19)], 11),
            (vec![Inout, Inout], vec![(0, 11), (0, 19)], 11),
        ] {
            let ops = [(Op::Init(0), 1), (call(0, &args), 10)];
            assert_eq!(
                check_calls(vec![block(&ops, Edge::Return)], &[&modes], true).unwrap_err(),
                Failure::Reject {
                    code: "LOAN_CONFLICT",
                    local: 0,
                    span: span(19),
                    conflict: Some(span(conflict))
                }
            );
        }
    }

    #[test]
    fn move_in_one_arm_reaches_every_argument_mode_after_join() {
        use Mode::{Inout, Own, Shared};
        for (mode, code) in [
            (Inout, "LOAN_UNAVAILABLE"),
            (Shared, "LOAN_UNAVAILABLE"),
            (Own, "MOVE_UNAVAILABLE"),
        ] {
            let blocks = vec![
                block(&[(Op::Init(1), 1)], Edge::Branch(1, 2)),
                block(&[(call(0, &[(1, 11)]), 10)], Edge::Goto(3)),
                block(&[], Edge::Goto(3)),
                block(&[(call(1, &[(1, 31)]), 30)], Edge::Return),
            ];
            assert_eq!(
                check_calls(blocks, &[&[Own], &[mode]], true).unwrap_err(),
                Failure::Reject {
                    code,
                    local: 1,
                    span: span(31),
                    conflict: None
                }
            );
        }
    }

    #[test]
    fn immutable_inout_has_priority_and_diagnostics_use_argument_positions() {
        use Mode::{Inout, Own, Shared};
        let ops = [(Op::Move(0), 50), (call(0, &[(1, 21)]), 20)];
        assert_eq!(
            check_calls(vec![block(&ops, Edge::Return)], &[&[Inout]], false).unwrap_err(),
            Failure::Reject {
                code: "LOAN_IMMUTABLE",
                local: 1,
                span: span(21),
                conflict: None
            }
        );
        let ops = [(Op::Init(0), 1), (call(0, &[(0, 11), (0, 15)]), 10)];
        assert_eq!(
            check_calls(vec![block(&ops, Edge::Return)], &[&[Own, Shared]], true).unwrap_err(),
            Failure::Reject {
                code: "LOAN_UNAVAILABLE",
                local: 0,
                span: span(15),
                conflict: None
            }
        );
    }

    #[test]
    fn different_initializers_on_both_arms_allow_a_transfer_after_the_join() {
        let checked = check(vec![
            block(&[], Edge::Branch(1, 2)),
            block(&[(Op::Init(0), 10)], Edge::Goto(3)),
            block(&[(Op::Init(0), 20)], Edge::Goto(3)),
            block(&[(Op::Transfer { from: 0, to: 1 }, 30)], Edge::Goto(4)),
            block(&[(Op::Move(1), 40), (Op::Init(0), 41)], Edge::Return),
        ])
        .unwrap();
        assert_eq!(checked.graph().input().blocks.len(), 5);
    }

    #[test]
    fn consuming_on_one_arm_rejects_both_kinds_of_read_at_the_join() {
        for read in [Op::Move(0), Op::Transfer { from: 0, to: 1 }] {
            let result = check(vec![
                block(&[(Op::Init(0), 1)], Edge::Branch(2, 1)),
                block(&[(Op::Move(0), 10)], Edge::Goto(3)),
                block(&[], Edge::Goto(3)),
                block(&[(read, 39)], Edge::Return),
            ]);
            assert_eq!(
                result.unwrap_err(),
                Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: 0,
                    span: span(39),
                    conflict: None,
                }
            );
        }
    }

    #[test]
    fn either_arm_holding_the_destination_forbids_writing_at_the_join() {
        for write in [Op::Init(1), Op::Transfer { from: 0, to: 1 }] {
            let result = check(vec![
                block(&[(Op::Init(0), 1)], Edge::Branch(1, 2)),
                block(&[], Edge::Goto(3)),
                block(&[(Op::Init(1), 20)], Edge::Goto(3)),
                block(&[(write, 39)], Edge::Return),
            ]);
            assert!(matches!(result, Err(Failure::Invalid(_))));
        }
    }

    #[test]
    fn transfer_recovery_from_an_empty_source_leaves_destination_empty() {
        let ops = [(Op::Transfer { from: 0, to: 1 }, 1), (Op::Init(1), 3)];
        assert_eq!(
            check(vec![block(&ops, Edge::Return)]).unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 0,
                span: span(1),
                conflict: None
            }
        );
    }

    #[test]
    fn transfer_recovery_from_a_maybe_source_preserves_both_path_outcomes() {
        let after_transfer = |op| {
            vec![
                block(&[], Edge::Branch(1, 2)),
                block(&[(Op::Init(0), 5)], Edge::Goto(3)),
                block(&[], Edge::Goto(3)),
                block(&[(Op::Transfer { from: 0, to: 1 }, 40)], Edge::Goto(4)),
                block(&[(op, 20)], Edge::Return),
            ]
        };
        // 后执行的 Move 源码位置在前，用首诊断验证目标并非必定可用。
        assert_eq!(
            check(after_transfer(Op::Move(1))).unwrap_err(),
            Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: span(20),
                conflict: None
            }
        );
        assert!(matches!(
            check(after_transfer(Op::Init(1))),
            Err(Failure::Invalid(_))
        ));
    }

    #[test]
    fn first_rejection_uses_source_order_and_invalid_graphs_take_precedence() {
        for edge in [Edge::Branch(1, 2), Edge::Branch(2, 1)] {
            let branches = |right: &[(Op, usize)]| {
                vec![
                    block(&[], edge),
                    block(&[(Op::Move(0), 50)], Edge::Return),
                    block(right, Edge::Return),
                ]
            };
            assert_eq!(
                check(branches(&[(Op::Move(1), 10)])).unwrap_err(),
                Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: 1,
                    span: span(10),
                    conflict: None,
                }
            );
            assert!(matches!(
                check(branches(&[(Op::Init(0), 60), (Op::Init(0), 61)])),
                Err(Failure::Invalid(_))
            ));
        }
    }

    #[test]
    fn entry_slots_and_transferred_sources_are_unavailable() {
        for ops in [
            vec![(Op::Move(1), 60)],
            vec![
                (Op::Init(1), 10),
                (Op::Transfer { from: 1, to: 0 }, 20),
                (Op::Move(1), 60),
            ],
        ] {
            assert_eq!(
                check(vec![block(&ops, Edge::Return)]).unwrap_err(),
                Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: 1,
                    span: span(60),
                    conflict: None,
                }
            );
        }
    }
}
