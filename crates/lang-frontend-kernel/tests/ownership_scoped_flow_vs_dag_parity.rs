//! SPEC-1154：200 组确定性随机 `scoped` 显式寿命 DAG 的 `dag_flags` vs `flow_flags` 差分一致性。
use lang_frontend_kernel::cleanup::{dag_flags, flow_flags};
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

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

fn stmt(op: Op, start: usize, end: usize) -> Statement {
    Statement {
        op,
        span: Span { start, end },
    }
}

fn make_scoped_dag(seed: u64) -> Input {
    let mut rng = Rng(seed);
    let mut cursor = 1;
    let mut next_span = || {
        let s = cursor;
        cursor += 4;
        (s, s + 3)
    };

    let mut b0 = Vec::new();
    let (s, e) = next_span();
    b0.push(stmt(Op::StorageLive(0), s, e));
    if rng.range(2) == 1 {
        let (s, e) = next_span();
        b0.push(stmt(Op::Init(0), s, e));
    }

    let make_arm = |rng: &mut Rng, next_span: &mut dyn FnMut() -> (usize, usize)| {
        let mut stmts = Vec::new();
        match rng.range(4) {
            0 => {}
            1 => {
                let (s, e) = next_span();
                stmts.push(stmt(Op::Init(0), s, e));
            }
            2 => {
                let (s, e) = next_span();
                stmts.push(stmt(Op::Move(0), s, e));
            }
            _ => {
                let (s, e) = next_span();
                stmts.push(stmt(Op::Init(0), s, e));
                let (s, e) = next_span();
                stmts.push(stmt(Op::Move(0), s, e));
            }
        }
        stmts
    };

    let b1 = make_arm(&mut rng, &mut next_span);
    let b2 = make_arm(&mut rng, &mut next_span);

    let mut b3 = Vec::new();
    match rng.range(3) {
        0 => {}
        1 => {
            let (s, e) = next_span();
            b3.push(stmt(Op::Move(0), s, e));
        }
        _ => {
            let (s, e) = next_span();
            b3.push(stmt(Op::ReplaceFresh(0), s, e));
        }
    }
    let (s, e) = next_span();
    b3.push(stmt(Op::StorageDead(0), s, e));

    Input {
        source_len: cursor + 20,
        types: vec![TypeClass::LexicalResource],
        locals: vec![Local {
            ty: 0,
            scoped: true,
            root: Root::Owned,
            mutable: true,
        }],
        callees: vec![],
        entry: 0,
        blocks: vec![
            Block {
                statements: b0,
                edge: Edge::Branch(1, 2),
                span: Span { start: 0, end: 1 },
            },
            Block {
                statements: b1,
                edge: Edge::Goto(3),
                span: Span { start: 0, end: 1 },
            },
            Block {
                statements: b2,
                edge: Edge::Goto(3),
                span: Span { start: 0, end: 1 },
            },
            Block {
                statements: b3,
                edge: Edge::Return,
                span: Span { start: 0, end: 1 },
            },
        ],
    }
}

#[test]
fn scoped_dag_parity_matches_between_dag_flags_and_flow_flags() {
    let mut accepted = 0usize;
    let mut rejected = 0usize;
    for seed in 1..=200u64 {
        let input = make_scoped_dag(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let f = check_flow(input.clone());
        let df = dag_flags(&input);
        let ff = flow_flags(&input);
        assert_eq!(df.is_ok(), ff.is_ok(), "flags verdict mismatch seed={seed}");
        assert_eq!(f.is_ok(), df.is_ok(), "flow vs dag verdict seed={seed}");
        if let (Ok(d), Ok(fl)) = (df, ff) {
            assert_eq!(d.returns, fl.returns, "returns seed={seed}");
            assert_eq!(d.overwrites, fl.overwrites, "overwrites seed={seed}");
            assert_eq!(d.storage_ends, fl.storage_ends, "storage_ends seed={seed}");
            assert_eq!(d.flags, fl.flags, "flags seed={seed}");
            assert_eq!(d.writes, fl.writes, "writes seed={seed}");
            assert_eq!(d.immediate, fl.immediate, "immediate seed={seed}");
            accepted += 1;
        } else {
            rejected += 1;
        }
    }
    assert!(
        accepted > 0 && rejected > 0,
        "accepted={accepted} rejected={rejected}"
    );
}
