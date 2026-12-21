//! `validate` + `analyze` + `return_flags` 与 `check_flow` + `dag_flags` + `flow_flags`
//! 跨入口差分一致性验证（SPEC-1140）。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::{dag_flags, flow_flags, return_flags};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{analyze, check_flow};

const S: Span = Span { start: 0, end: 8 };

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

    fn pick(&mut self, n: usize) -> usize {
        (self.next() as usize) % n
    }
}

fn gen_dag(rng: &mut Rng) -> Input {
    let locals = 2;
    let body_blocks = 1 + rng.pick(4);
    let exit_id = 1 + body_blocks;
    let mut blocks = Vec::with_capacity(exit_id + 1);

    let make_stmts = |rng: &mut Rng, count: usize| {
        let mut stmts = Vec::with_capacity(count);
        for i in 0..count {
            let span = Span {
                start: i * 4,
                end: i * 4 + 3,
            };
            let op = match rng.pick(5) {
                0 => Op::Init(rng.pick(locals)),
                1 => Op::Move(rng.pick(locals)),
                2 => Op::ReplaceFresh(rng.pick(locals)),
                _ => Op::Transfer {
                    from: rng.pick(locals),
                    to: rng.pick(locals),
                },
            };
            if matches!(op, Op::Transfer { from, to } if from == to) {
                stmts.push(Statement {
                    op: Op::Init(0),
                    span,
                });
            } else {
                stmts.push(Statement { op, span });
            }
        }
        stmts
    };

    // entry 0 -> branch into first body blocks or exit
    let e0 = if body_blocks == 1 {
        Edge::Goto(1)
    } else {
        Edge::Branch(1, 2)
    };
    blocks.push(Block {
        statements: {
            let n = rng.pick(3);
            make_stmts(rng, n)
        },
        edge: e0,
        span: S,
    });

    for id in 1..=body_blocks {
        let next = if id == body_blocks || rng.pick(2) == 0 {
            Edge::Goto(exit_id)
        } else {
            Edge::Branch(id + 1, exit_id)
        };
        blocks.push(Block {
            statements: {
                let n = rng.pick(3);
                make_stmts(rng, n)
            },
            edge: next,
            span: S,
        });
    }

    blocks.push(Block {
        statements: vec![],
        edge: Edge::Return,
        span: S,
    });

    Input {
        source_len: 32,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: true,
            };
            locals
        ],
        entry: 0,
        blocks,
    }
}

#[test]
fn analyze_and_check_flow_agree_across_300_seeded_lexical_dags() {
    let mut rng = Rng(0x51EC_1140_CAFE_BABEu64);
    let mut accepted = 0usize;
    let mut rejected = 0usize;
    let mut invalid = 0usize;

    for case in 0..300 {
        let input = gen_dag(&mut rng);
        let validated = validate(input.clone()).expect("generated DAG must be valid");
        let analyze_res = analyze(validated);
        let flow_res = check_flow(input.clone());

        match (analyze_res, flow_res) {
            (Ok(checked), Ok(())) => {
                accepted += 1;
                let ret = return_flags(&checked).expect("return_flags");
                let dag = dag_flags(&input).expect("dag_flags");
                let flow = flow_flags(&input).expect("flow_flags");
                assert_eq!(dag, flow, "case {case}: dag_flags != flow_flags");
                assert_eq!(ret.returns, dag.returns, "case {case}: returns mismatch");
                assert_eq!(
                    ret.overwrites, dag.overwrites,
                    "case {case}: overwrites mismatch"
                );
                assert_eq!(ret.flags, dag.flags, "case {case}: flags mismatch");
                assert_eq!(ret.writes, dag.writes, "case {case}: writes mismatch");
            }
            (Err(a @ Failure::Reject { .. }), Err(f @ Failure::Reject { .. })) => {
                assert_eq!(a, f, "case {case}: reject mismatch");
                rejected += 1;
            }
            (Err(Failure::Invalid(_)), Err(Failure::Invalid(_))) => {
                invalid += 1;
            }
            (Err(Failure::Unsupported(a)), Err(Failure::Unsupported(f))) => {
                assert_eq!(a, f, "case {case}: unsupported mismatch");
            }
            (analyze_res, flow_res) => {
                panic!(
                    "case {case}: outcome class mismatch: analyze={:?} vs check_flow={flow_res:?}",
                    analyze_res.as_ref().err()
                );
            }
        }
    }

    assert!(
        accepted > 0 && rejected > 0,
        "corpus should cover both accepted and rejected DAGs (accepted={accepted}, rejected={rejected}, invalid={invalid})"
    );
}
