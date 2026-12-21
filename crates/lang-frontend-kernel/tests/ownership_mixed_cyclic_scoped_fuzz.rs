//! SPEC-1155：1,000 组确定性随机混合 CFG（循环 + `scoped` + `BorrowKind` + 多出口）压力与差分测试。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{
    Argument, Block, BorrowKind, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement,
    TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, check_flow_in_loop_order};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn range(&mut self, upper: usize) -> usize {
        (self.next() as usize) % upper
    }
}

fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn whole_arg(local: usize, start: usize, end: usize) -> Argument {
    Argument {
        local,
        span: span(start, end),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

fn borrow_kind(choice: usize) -> BorrowKind {
    match choice {
        0 => BorrowKind::Shared,
        1 => BorrowKind::Exclusive,
        2 => BorrowKind::Reserved,
        _ => BorrowKind::IterationSource,
    }
}

fn make_mixed_cfg(seed: u64) -> Input {
    let mut rng = Rng(seed);
    let mut cursor = 1usize;
    let mut next_span = || {
        let s = cursor;
        cursor += 6;
        span(s, s + 5)
    };

    let scoped = rng.range(2) == 1;
    let mutable = rng.range(4) != 0;
    let kind = borrow_kind(rng.range(4));

    // b0 (entry): optional StorageLive, optional Init -> Goto(1)
    let mut b0 = Vec::new();
    if scoped {
        let sp = next_span();
        b0.push(Statement {
            op: Op::StorageLive(0),
            span: sp,
        });
    }
    if rng.range(3) != 0 {
        let sp = next_span();
        b0.push(Statement {
            op: Op::Init(0),
            span: sp,
        });
    }

    // b1 (loop header): Branch(2: body, 3: exit)
    // b2 (loop body): optional borrow open/op/close, optional read/take/reinit -> Branch(1: back-edge, 4: early exit)
    let mut b2 = Vec::new();
    let use_borrow = rng.range(2) == 1;
    if use_borrow {
        let sp = next_span();
        let src = whole_arg(0, sp.start + 1, sp.end - 1);
        b2.push(Statement {
            op: Op::BorrowOpen {
                borrow: 0,
                source: src,
                tail: Box::new([]),
                kind,
            },
            span: sp,
        });
    }
    match rng.range(5) {
        0 => {
            let sp = next_span();
            let arg = whole_arg(0, sp.start + 1, sp.end - 1);
            b2.push(Statement {
                op: Op::CallUnit {
                    callee: 0, // Shared
                    reserved_receiver: false,
                    arguments: vec![arg],
                },
                span: sp,
            });
        }
        1 => {
            let sp = next_span();
            let arg = whole_arg(0, sp.start + 1, sp.end - 1);
            b2.push(Statement {
                op: Op::CallUnit {
                    callee: 1, // Own
                    reserved_receiver: false,
                    arguments: vec![arg],
                },
                span: sp,
            });
        }
        2 => {
            let sp = next_span();
            b2.push(Statement {
                op: Op::Move(0),
                span: sp,
            });
        }
        3 => {
            let sp = next_span();
            b2.push(Statement {
                op: Op::Init(0),
                span: sp,
            });
        }
        _ => {}
    }
    if use_borrow && rng.range(5) != 0 {
        let sp = next_span();
        b2.push(Statement {
            op: Op::BorrowClose(0),
            span: sp,
        });
    }
    let body_edge = if rng.range(3) == 0 {
        Edge::Branch(1, 4)
    } else {
        Edge::Goto(1)
    };

    // b3 (normal exit): optional read/take + optional StorageDead -> Return
    let mut b3 = Vec::new();
    if rng.range(2) == 1 {
        let sp = next_span();
        let arg = whole_arg(0, sp.start + 1, sp.end - 1);
        b3.push(Statement {
            op: Op::CallUnit {
                callee: rng.range(2),
                reserved_receiver: false,
                arguments: vec![arg],
            },
            span: sp,
        });
    }
    if scoped {
        let sp = next_span();
        b3.push(Statement {
            op: Op::StorageDead(0),
            span: sp,
        });
    }

    // b4 (early exit): optional StorageDead -> Return
    let mut b4 = Vec::new();
    if scoped {
        let sp = next_span();
        b4.push(Statement {
            op: Op::StorageDead(0),
            span: sp,
        });
    }

    Input {
        source_len: cursor + 20,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped,
            root: Root::Owned,
            mutable,
        }],
        callees: vec![
            vec![Parameter {
                ty: 0,
                mode: Mode::Shared,
            }],
            vec![Parameter {
                ty: 0,
                mode: Mode::Own,
            }],
        ],
        entry: 0,
        blocks: vec![
            Block {
                statements: b0,
                edge: Edge::Goto(1),
                span: span(0, 1),
            },
            Block {
                statements: Vec::new(),
                edge: Edge::Branch(2, 3),
                span: span(0, 1),
            },
            Block {
                statements: b2,
                edge: body_edge,
                span: span(0, 1),
            },
            Block {
                statements: b3,
                edge: Edge::Return,
                span: span(0, 1),
            },
            Block {
                statements: b4,
                edge: Edge::Return,
                span: span(0, 1),
            },
        ],
    }
}

fn verdict_kind(res: &Result<(), Failure>) -> &'static str {
    match res {
        Ok(()) => "ok",
        Err(Failure::Reject { .. }) => "reject",
        Err(Failure::Invalid(_)) => "invalid",
        Err(Failure::Unsupported(_)) => "unsupported",
    }
}

#[test]
fn mixed_cyclic_scoped_borrow_fuzz_preserves_verdict_parity_and_determinism() {
    let mut counts = [0usize; 4]; // ok, reject, invalid, unsupported
    for seed in 1..=1000u64 {
        let input = make_mixed_cfg(seed.wrapping_mul(0xD6E8_FEB8_6659_FD93));
        let plain = check_flow(input.clone());
        let ordered = check_flow_in_loop_order(&input, &[], &[(1, 2)]);
        let plain_again = check_flow(input);

        // 确定性与无静音集合下的判定种类一致性。
        assert_eq!(plain, plain_again, "non-deterministic on seed={seed}");
        assert_eq!(
            verdict_kind(&plain),
            verdict_kind(&ordered),
            "verdict mismatch on seed={seed}: plain={plain:?} ordered={ordered:?}"
        );

        match verdict_kind(&plain) {
            "ok" => counts[0] += 1,
            "reject" => counts[1] += 1,
            "invalid" => counts[2] += 1,
            _ => counts[3] += 1,
        }
    }
    assert!(
        counts[0] > 0 && counts[1] > 0 && counts[2] > 0,
        "expected diverse outcomes across 1000 seeds, got ok={} reject={} invalid={} unsupported={}",
        counts[0],
        counts[1],
        counts[2],
        counts[3]
    );
}
