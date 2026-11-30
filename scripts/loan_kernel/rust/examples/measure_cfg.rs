//! 用串联菱形和带出口的回边测量各离线阶段；输入构造和打印排除在计时外。
use std::time::Instant;

use koven_offline_kernel::input::{Block, Edge, Input, Local, Op, Span, Statement, TypeClass};
use koven_offline_kernel::{Failure, cleanup, graph, ownership};

fn diamonds(depth: usize, back_edge: bool) -> Input {
    let site = Span { start: 0, end: 1 };
    let block = |ops: Vec<Op>, edge| Block {
        statements: ops
            .into_iter()
            .map(|op| Statement { op, span: site })
            .collect(),
        edge,
        span: site,
    };
    let mut blocks = Vec::new();
    for i in 0..depth {
        let id = blocks.len();
        let init = if i == 0 { vec![Op::Init(0)] } else { vec![] };
        blocks.push(block(init, Edge::Branch(id + 1, id + 2)));
        blocks.push(block(
            vec![
                Op::Transfer { from: 0, to: 1 },
                Op::Transfer { from: 1, to: 0 },
            ],
            Edge::Goto(id + 3),
        ));
        blocks.push(block(vec![], Edge::Goto(id + 3)));
    }
    if back_edge {
        blocks.push(block(vec![], Edge::Branch(0, blocks.len() + 1)));
    }
    blocks.push(block(vec![], Edge::Return));
    Input {
        source_len: 1,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                mutable: false
            };
            2
        ],
        callees: vec![],
        entry: 0,
        blocks,
    }
}

fn main() {
    println!("diamonds\tback_edge\tblocks\treturn_paths\tvalidate_ns\townership_ns\tcleanup_ns");
    for (depth, cycle) in [
        (1, false),
        (4, false),
        (8, false),
        (10, false),
        (11, false),
        (1, true),
    ] {
        let input = diamonds(depth, cycle);
        let blocks = input.blocks.len();
        let start = Instant::now();
        let validated = graph::validate(input);
        let validate_ns = start.elapsed().as_nanos();
        if cycle {
            assert!(matches!(
                validated,
                Err(Failure::Unsupported("reachable cycle"))
            ));
            println!("{depth}\ttrue\t{blocks}\tunsupported-cycle\t{validate_ns}\t-\t-");
            continue;
        }
        let start = Instant::now();
        let checked = ownership::analyze(validated.unwrap()).unwrap();
        let ownership_ns = start.elapsed().as_nanos();
        let start = Instant::now();
        let plan = cleanup::plan(&checked);
        let cleanup_ns = start.elapsed().as_nanos();
        let paths = match plan {
            Ok(plan) => {
                assert_eq!(plan.len(), 1 << depth);
                assert!(
                    plan.values()
                        .all(|actions| actions.len() == 1 && actions[0].owner == 0)
                );
                plan.len().to_string()
            }
            Err(Failure::Unsupported(reason)) if depth == 11 => format!("unsupported ({reason})"),
            other => panic!("unexpected cleanup verdict: {other:?}"),
        };
        println!("{depth}\tfalse\t{blocks}\t{paths}\t{validate_ns}\t{ownership_ns}\t{cleanup_ns}");
    }
}
