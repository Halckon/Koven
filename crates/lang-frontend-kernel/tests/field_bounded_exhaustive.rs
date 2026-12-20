//! 一级字段的有界穷举对照（字段级 place 提案 §5 的形式化验收）。在一个移动专属根（两个 Copyable
//! 字段 `a`、`b`）上，枚举至多三条语句的全部直线序列（借用局部的开闭、单实参与双实参调用、字段写入、
//! 移出与整值替换），把 `check_flow` 与本文件按规则写成的参照模型逐一对照：是否接受、首个被拒绝的
//! 语句必须一致，内核给出的诊断码须是参照模型对该语句给出的码之一（只比较码集合，不把内核内部的
//! 报告优先级抄进参照模型）。
//!
//! 参照规则：整根与任一字段重叠，同一字段与自身重叠。持有中的借用局部与重叠的排他访问（Inout、
//! 移出、整值替换、字段写入）冲突。同一调用中，先前的 Inout 与之后任何重叠实参冲突，先前的 Shared
//! 与之后重叠的 Inout 或移出冲突；复制（Copyable 字段的 Own 实参）只与先前重叠的 Inout 冲突，不移出根。
//! 根须可用；整值替换重新初始化根。方法调用的整根 Inout receiver 是两阶段的（Guide 10）：实参求值期间
//! Reserved，之后的复制不与之冲突，其余重叠实参照常冲突（激活时仍存活）。独占持有（闭包捕获提案 L0，
//! 只借整根）与任何重叠访问冲突：共享读取（Shared 实参、复制、共享借用局部的开启）只与独占持有冲突，
//! 开启独占持有与任何持有冲突。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Field, FieldAccess, FieldPlace, Input, Local, Mode, Op,
    Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

/// 访问的 place：整根或两个字段之一。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Whole,
    A,
    B,
}

use Place::{A, B, Whole};

fn overlaps(p: Place, q: Place) -> bool {
    p == Whole || q == Whole || p == q
}

/// 调用实参的访问方式。`Own` 落在整根上是移出，落在字段上是复制。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Access {
    Shared,
    Inout,
    Own,
}

#[derive(Clone, Debug)]
enum Step {
    /// 借用局部；为真时是独占持有（只借整根）。
    Open(usize, Place, bool),
    Close(usize),
    /// 实参；为真时第一个实参是两阶段 receiver。
    Call(Vec<(Access, Place)>, bool),
    Write(Place),
    Move,
    Replace,
}

const CONFLICT: &str = "LOAN_CONFLICT";
const LOAN_UNAVAILABLE: &str = "LOAN_UNAVAILABLE";
const MOVE_UNAVAILABLE: &str = "MOVE_UNAVAILABLE";

/// 字母表。双实参调用取一组覆盖各类调用内冲突的组合。
fn alphabet() -> Vec<Step> {
    let mut steps = Vec::new();
    for borrow in 0..2 {
        for place in [Whole, A, B] {
            steps.push(Step::Open(borrow, place, false));
        }
        steps.push(Step::Open(borrow, Whole, true));
        steps.push(Step::Close(borrow));
    }
    let arguments = [
        (Access::Shared, Whole),
        (Access::Shared, A),
        (Access::Inout, Whole),
        (Access::Inout, A),
        (Access::Inout, B),
        (Access::Own, Whole),
        (Access::Own, A),
        (Access::Own, B),
    ];
    for argument in arguments {
        steps.push(Step::Call(vec![argument], false));
        steps.push(Step::Call(vec![(Access::Inout, Whole), argument], true));
    }
    let pairs = [
        (Access::Inout, A),
        (Access::Inout, Whole),
        (Access::Shared, A),
        (Access::Own, A),
        (Access::Own, B),
        (Access::Own, Whole),
    ];
    for first in pairs {
        for second in pairs {
            steps.push(Step::Call(vec![first, second], false));
        }
    }
    steps.extend([Step::Write(A), Step::Write(B), Step::Move, Step::Replace]);
    steps
}

/// 参照模型：首个被拒绝的语句及其可能的诊断码；全部接受时为 None。只接受开闭配对合法的序列。
fn reference(steps: &[Step]) -> Option<(usize, Vec<&'static str>)> {
    let mut available = true;
    let mut held: [Option<(Place, bool)>; 2] = [None, None];
    for (index, step) in steps.iter().enumerate() {
        let mut codes = Vec::new();
        let held_overlap = |place: Place| held.iter().flatten().any(|h| overlaps(h.0, place));
        let exclusive_overlap =
            |place: Place| held.iter().flatten().any(|h| h.1 && overlaps(h.0, place));
        match step {
            Step::Open(borrow, place, exclusive) => {
                if *exclusive && held_overlap(*place) || exclusive_overlap(*place) {
                    codes.push(CONFLICT);
                }
                if !available {
                    codes.push(LOAN_UNAVAILABLE);
                }
                held[*borrow] = Some((*place, *exclusive));
            }
            Step::Close(borrow) => held[*borrow] = None,
            Step::Write(place) => {
                if held_overlap(*place) {
                    codes.push(CONFLICT);
                }
                if !available {
                    codes.push(LOAN_UNAVAILABLE);
                }
            }
            Step::Move => {
                if held_overlap(Whole) {
                    codes.push(CONFLICT);
                }
                if !available {
                    codes.push(MOVE_UNAVAILABLE);
                }
                available = false;
            }
            Step::Replace => {
                if held_overlap(Whole) {
                    codes.push(CONFLICT);
                }
                available = true;
            }
            Step::Call(arguments, reserved) => {
                let mut earlier: Vec<(Access, Place)> = Vec::new();
                for &(access, place) in arguments {
                    let copy = access == Access::Own && place != Whole;
                    let exclusive = !copy && access != Access::Shared;
                    if exclusive && held_overlap(place) || exclusive_overlap(place) {
                        codes.push(CONFLICT);
                    }
                    if !available {
                        codes.push(if access == Access::Own {
                            MOVE_UNAVAILABLE
                        } else {
                            LOAN_UNAVAILABLE
                        });
                    }
                    // 两阶段 receiver（第 0 项）在复制时仍是 Reserved。
                    let within = earlier.iter().enumerate().any(|(i, &(prior, at))| {
                        overlaps(at, place)
                            && !(*reserved && i == 0 && copy)
                            && (prior == Access::Inout || prior == Access::Shared && exclusive)
                    });
                    if within {
                        codes.push(CONFLICT);
                    }
                    if access == Access::Own && place == Whole {
                        available = false;
                    }
                    // 复制是瞬时读取，不留在调用内的活跃借用中。
                    if !copy {
                        earlier.push((access, place));
                    }
                }
            }
        }
        if !codes.is_empty() {
            return Some((index, codes));
        }
    }
    None
}

fn field(place: Place) -> Option<FieldPlace> {
    let start = match place {
        Whole => return None,
        A => 1,
        B => 6,
    };
    Some(FieldPlace {
        field: Field {
            owner: 0,
            ty: 1,
            span: Span {
                start,
                end: start + 4,
            },
        },
        access: FieldAccess::Payload,
    })
}

/// 第 i 条语句的区间为 `[10(i+1), 10(i+1)+9)`，实参区间依次从 `+1`、`+5` 起；末尾补齐关闭仍开启的
/// 借用局部。
fn input(steps: &[Step]) -> Input {
    let mut callees = Vec::new();
    let mut statements = vec![Statement {
        op: Op::Init(0),
        span: Span { start: 0, end: 1 },
    }];
    let argument = |place: Place, start: usize| Argument {
        local: 0,
        span: Span {
            start,
            end: start + 3,
        },
        field: field(place),
        element: None,
        receiver: false,
        name: None,
    };
    let mut open = [false, false];
    for (index, step) in steps.iter().enumerate() {
        let at = 10 * (index + 1);
        let op = match step {
            Step::Open(borrow, place, exclusive) => {
                open[*borrow] = true;
                Op::BorrowOpen {
                    tail: Box::default(),
                    borrow: *borrow,
                    kind: if *exclusive {
                        BorrowKind::Exclusive
                    } else {
                        BorrowKind::Shared
                    },
                    source: argument(*place, at + 1),
                }
            }
            Step::Close(borrow) => {
                open[*borrow] = false;
                Op::BorrowClose(*borrow)
            }
            Step::Write(place) => Op::Write(argument(*place, at + 1)),
            Step::Move => Op::Move(0),
            Step::Replace => Op::ReplaceFresh(0),
            Step::Call(arguments, reserved) => {
                callees.push(
                    arguments
                        .iter()
                        .map(|&(access, place)| Parameter {
                            ty: usize::from(place != Whole),
                            mode: match access {
                                Access::Shared => Mode::Shared,
                                Access::Inout => Mode::Inout,
                                Access::Own => Mode::Own,
                            },
                        })
                        .collect(),
                );
                Op::CallUnit {
                    reserved_receiver: *reserved,
                    callee: callees.len() - 1,
                    arguments: arguments
                        .iter()
                        .enumerate()
                        .map(|(i, &(_, place))| argument(place, at + 1 + 4 * i))
                        .collect(),
                }
            }
        };
        statements.push(Statement {
            op,
            span: Span {
                start: at,
                end: at + 9,
            },
        });
    }
    for (borrow, still) in open.into_iter().enumerate() {
        if still {
            statements.push(Statement {
                op: Op::BorrowClose(borrow),
                span: Span {
                    start: 10 * (steps.len() + 1 + borrow),
                    end: 10 * (steps.len() + 1 + borrow) + 1,
                },
            });
        }
    }
    Input {
        source_len: 1000,
        types: vec![TypeClass::PureMoveOnly, TypeClass::Copyable],
        locals: vec![Local {
            ty: 0,
            mutable: true,
            scoped: false,
            root: Root::Owned,
        }],
        callees,
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: Span {
                start: 0,
                end: 1000,
            },
        }],
    }
}

/// 开闭配对合法：借用局部按编号依次各开启一次（内核要求每个借用局部恰有一处开启），只关闭已开启的。
fn well_paired(steps: &[Step]) -> bool {
    let mut opened = 0;
    let mut open = [false, false];
    steps.iter().all(|step| match step {
        Step::Open(borrow, ..) if *borrow == opened => {
            opened += 1;
            open[*borrow] = true;
            true
        }
        Step::Open(..) => false,
        Step::Close(borrow) => std::mem::replace(&mut open[*borrow], false),
        _ => true,
    })
}

#[test]
fn field_level_check_flow_matches_the_reference_on_all_short_sequences() {
    let alphabet = alphabet();
    let mut sequences: Vec<Vec<Step>> = vec![Vec::new()];
    let mut checked = 0;
    for _ in 0..3 {
        let mut longer = Vec::new();
        for prefix in &sequences {
            for step in &alphabet {
                let mut steps = prefix.clone();
                steps.push(step.clone());
                if !well_paired(&steps) {
                    continue;
                }
                let expected = reference(&steps);
                let actual = match check_flow(input(&steps)) {
                    Ok(()) => None,
                    Err(Failure::Reject { code, span, .. }) => Some((span.start / 10 - 1, code)),
                    Err(other) => panic!("{steps:?}: {other:?}"),
                };
                match (&expected, actual) {
                    (None, None) => {}
                    (Some((index, codes)), Some((at, code))) if *index == at => {
                        assert!(codes.contains(&code), "{steps:?}: {code} ∉ {codes:?}");
                    }
                    _ => panic!("{steps:?}: 参照 {expected:?}，内核 {actual:?}"),
                }
                checked += 1;
                // 已被拒绝的序列不再延长：之后的语句不影响首个拒绝。
                if expected.is_none() {
                    longer.push(steps);
                }
            }
        }
        sequences = longer;
    }
    assert!(checked > 10_000, "{checked}");
}
