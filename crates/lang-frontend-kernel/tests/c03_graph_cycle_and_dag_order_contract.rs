//! P1 / C03 `graph::validate` 拓扑序、循环拒绝与 `check_flow` 分工契约测试。
//!
//! 严格位于 ADR-0048 只读内核契约边界内：核对菱形 DAG 拓扑序、可达回边在 `graph::validate`
//! 报 `Unsupported` 而 `check_flow` 可正常接受、以及不可达块畸形引用优先报 `Invalid`。

use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::check_flow;

fn sp(start: usize, end: usize) -> Span {
    Span { start, end }
}

fn owned_lexical() -> Local {
    Local {
        ty: 0,
        scoped: false,
        root: Root::Owned,
        mutable: false,
    }
}

#[test]
fn c03_graph_validate_diamond_dag_orders_predecessors_before_join() {
    let input = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_lexical()],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Branch(1, 2),
                span: sp(0, 8),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: sp(10, 14),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(3),
                span: sp(16, 20),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(22, 28),
            },
        ],
    };

    let validated = graph::validate(input).expect("valid diamond DAG");
    let order = validated.order();
    assert_eq!(order.len(), 4);
    assert_eq!(order[0], 0);
    assert_eq!(order[3], 3);
    assert!(order.contains(&1) && order.contains(&2));
}

#[test]
fn c03_graph_validate_rejects_reachable_cycle_while_check_flow_accepts_safe_loop() {
    // 带安全回边的循环（循环体内不移出 slot 0）：check_flow 接受，graph::validate 返回 Unsupported。
    let loop_cfg = Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![owned_lexical()],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![Statement {
                    op: Op::Init(0),
                    span: sp(0, 4),
                }],
                edge: Edge::Goto(1),
                span: sp(0, 8),
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: sp(10, 14),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(1),
                span: sp(16, 20),
            },
            Block {
                statements: vec![],
                edge: Edge::Return,
                span: sp(22, 28),
            },
        ],
    };

    assert_eq!(check_flow(loop_cfg.clone()), Ok(()));
    assert!(matches!(
        graph::validate(loop_cfg),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn c03_graph_validate_unreachable_malformed_edge_precedes_cycle_and_unsupported_type() {
    // 不可达块 1 含有越界后继 Goto(9)，即使入口块 0 是自环且类型未解析，仍须优先报 Invalid。
    let malformed = Input {
        source_len: 32,
        types: vec![TypeClass::Unknown],
        callees: vec![],
        locals: vec![owned_lexical()],
        entry: 0,
        blocks: vec![
            Block {
                statements: vec![],
                edge: Edge::Goto(0),
                span: sp(0, 8),
            },
            Block {
                statements: vec![],
                edge: Edge::Goto(9),
                span: sp(10, 16),
            },
        ],
    };

    assert!(matches!(
        graph::validate(malformed),
        Err(Failure::Invalid(_))
    ));
}
