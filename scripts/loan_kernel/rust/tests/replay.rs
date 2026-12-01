//! 同一份类型化输入分别交给 Rust 和 Python，各自与手写的可观察结果比对。
mod flag_plan;

use koven_offline_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Span, Statement, TypeClass,
};
use koven_offline_kernel::{Failure, cleanup, graph, ownership};
use std::io::Write;
use std::process::{Command, Stdio};

fn block(ops: &[(Op, usize)], edge: Edge) -> Block {
    let statements = ops
        .iter()
        .map(|(op, start)| Statement {
            op: op.clone(),
            span: Span {
                start: *start,
                end: start + 2,
            },
        })
        .collect();
    Block {
        statements,
        edge,
        span: Span { start: 60, end: 61 },
    }
}

fn fixture(blocks: Vec<Block>) -> Input {
    Input {
        source_len: 64,
        types: vec![TypeClass::LexicalResource],
        callees: vec![],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                mutable: false,
            },
            Local {
                ty: 0,
                scoped: false,
                mutable: true,
            },
        ],
        entry: 0,
        blocks,
    }
}

// JSON 只携带枚举标签、布尔值和数字。Python 从这些已解析的字段构造自己的图。
fn fixture_json(input: &Input, plan: Option<&cleanup::ReturnFlagPlan>) -> String {
    assert!(
        input.locals.iter().all(|local| !local.scoped),
        "此对照只处理根槽"
    );
    let types = input
        .types
        .iter()
        .map(|ty| format!("\"{ty:?}\""))
        .collect::<Vec<_>>();
    let locals = input
        .locals
        .iter()
        .map(|l| format!("[{},{}]", l.ty, l.mutable))
        .collect::<Vec<_>>();
    let signatures = input
        .callees
        .iter()
        .map(|params| {
            let modes = params
                .iter()
                .map(|p| format!("\"{:?}\"", p.mode))
                .collect::<Vec<_>>();
            format!("[{}]", modes.join(","))
        })
        .collect::<Vec<_>>();
    let mut blocks = Vec::new();
    for (id, block) in input.blocks.iter().enumerate() {
        let mut statements = Vec::new();
        let mut writes = plan
            .and_then(|p| p.writes.get(&id))
            .into_iter()
            .flatten()
            .peekable();
        for (index, stmt) in block.statements.iter().enumerate() {
            let op = match &stmt.op {
                Op::CallUnit { callee, arguments } => {
                    let operands = arguments
                        .iter()
                        .map(|a| format!("[{},{},{}]", a.local, a.span.start, a.span.end))
                        .collect::<Vec<_>>();
                    format!("\"CallUnit\",{callee},[{}]", operands.join(","))
                }
                Op::StorageLive(_) | Op::StorageDead(_) => panic!("根槽不支持显式存储边界"),
                Op::Init(id) => format!("\"Init\",{id}"),
                Op::Move(id) => format!("\"Move\",{id}"),
                Op::Transfer { from, to } => format!("\"Transfer\",{from},{to}"),
            };
            statements.push(format!("[{},{},{}]", stmt.span.start, stmt.span.end, op));
            while let Some(write) = writes.next_if(|w| w.statement == index) {
                statements.push(format!(
                    "[{0},{0},\"SetFlag\",{1},{2}]",
                    stmt.span.end, write.owner, write.owned
                ));
            }
        }
        assert!(
            writes.next().is_none(),
            "块 {id} 的标志写入不在原语句序列内"
        );
        if let Some(slots) = plan.and_then(|p| p.returns.get(&id)) {
            assert!(matches!(block.edge, Edge::Return));
            for slot in slots {
                statements.push(format!(
                    "[{0},{0},\"Drop\",{1},{2}]",
                    block.span.start, slot.owner, !slot.always_owned
                ));
            }
        }
        let edge = match block.edge {
            Edge::Return => "\"Return\"".to_owned(),
            Edge::Goto(id) => format!("\"Goto\",{id}"),
            Edge::Branch(left, right) => format!("\"Branch\",{left},{right}"),
        };
        blocks.push(format!(
            "[[{}],[{},{},{}]]",
            statements.join(","),
            block.span.start,
            block.span.end,
            edge
        ));
    }
    format!(
        "{{\"callees\":[{}],\"types\":[{}],\"locals\":[{}],\"entry\":{},\"blocks\":[{}]}}",
        signatures.join(","),
        types.join(","),
        locals.join(","),
        input.entry,
        blocks.join(","),
    )
}

fn python_result(input: &Input, query: &str) -> String {
    python_fixture(&fixture_json(input, None), query)
}

fn python_fixture(fixture: &str, query: &str) -> String {
    let mut child = Command::new("python3")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.."))
        .args([
            "-B",
            "-m",
            "scripts.loan_kernel.rust.tests.replay_oracle",
            query,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("运行 Python 参考实现");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(fixture.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "Python 参考实现运行失败");
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

fn rust_verdict(input: Input) -> String {
    let flow = ownership::check_flow(input.clone());
    let dag = graph::validate(input)
        .and_then(ownership::analyze)
        .map(|_| ());
    assert_eq!(flow, dag, "两个 Rust 入口对同一 DAG 的完整结果应一致");
    verdict(flow)
}

fn verdict(result: Result<(), Failure>) -> String {
    match result {
        Ok(_) => "accept".into(),
        Err(Failure::Invalid(_)) => "invalid-graph".into(),
        Err(Failure::Unsupported(_)) => "unsupported".into(),
        Err(Failure::Reject {
            code,
            local,
            span,
            conflict,
        }) => {
            let conflict = conflict
                .map(|s| format!("{}..{}", s.start, s.end))
                .unwrap_or_else(|| "none".into());
            format!(
                "reject {code} {local} {}..{} {conflict}",
                span.start, span.end
            )
        }
    }
}

// 头块可直接退出，也可执行任意轮循环体后退出。
fn repeated_body(body: &[(Op, usize)], exit: &[(Op, usize)]) -> Input {
    fixture(vec![
        block(&[(Op::Init(1), 1)], Edge::Goto(1)),
        block(&[], Edge::Branch(2, 3)),
        block(body, Edge::Goto(1)),
        block(exit, Edge::Return),
    ])
}

fn assert_cyclic_replay(input: Input, expected: &str) {
    assert!(matches!(
        graph::validate(input.clone()),
        Err(Failure::Unsupported(_))
    ));
    assert_eq!(python_result(&input, "ownership"), expected);
    assert_eq!(verdict(ownership::check_flow(input)), expected);
}

#[test]
fn backedges_merge_with_the_function_entry_and_propagate_to_the_exit() {
    use Op::{Init, Move};
    assert_cyclic_replay(
        repeated_body(&[(Move(1), 20), (Init(1), 28)], &[(Move(1), 40)]),
        "accept",
    );
    assert_cyclic_replay(
        repeated_body(&[(Move(1), 20)], &[]),
        "reject MOVE_UNAVAILABLE 1 20..22 none",
    );
    // 出口先于循环体的源码位置，首诊断因此能证明回边也影响了退出路径。
    assert_cyclic_replay(
        repeated_body(&[(Move(1), 35)], &[(Move(1), 20)]),
        "reject MOVE_UNAVAILABLE 1 20..22 none",
    );
    // 首次进入时槽为空，此后每次回到入口时槽均有值。
    let entry_loop = fixture(vec![block(&[(Move(0), 5), (Init(0), 11)], Edge::Goto(0))]);
    assert_cyclic_replay(entry_loop, "reject MOVE_UNAVAILABLE 0 5..7 none");
}

#[test]
fn synchronous_borrows_end_on_each_iteration_and_owned_arguments_stay_consumed() {
    use Mode::{Inout, Own, Shared};
    for (modes, consume_after_call, expected) in [
        (vec![Inout], false, "accept"),
        (vec![Own], false, "reject MOVE_UNAVAILABLE 1 15..16 none"),
        (vec![Shared], true, "reject LOAN_UNAVAILABLE 1 15..16 none"),
        (
            vec![Shared, Inout],
            false,
            "reject LOAN_CONFLICT 1 16..17 15..16",
        ),
    ] {
        let arguments = (15..15 + modes.len())
            .map(|start| Argument {
                local: 1,
                span: Span {
                    start,
                    end: start + 1,
                },
            })
            .collect();
        let mut body = vec![(
            Op::CallUnit {
                callee: 0,
                arguments,
            },
            15,
        )];
        if consume_after_call {
            body.push((Op::Move(1), 29));
        }
        let mut input = repeated_body(&body, &[]);
        input.callees.push(
            modes
                .into_iter()
                .map(|mode| Parameter { ty: 0, mode })
                .collect(),
        );
        assert_cyclic_replay(input, expected);
    }
}

#[test]
fn whole_value_replay_matches_python_and_handwritten_expectations() {
    use Edge::{Branch, Goto, Return};
    use Op::{Init, Move, Transfer};
    let transfer = Transfer { from: 0, to: 1 };
    let straight = fixture(vec![block(
        &[(Init(0), 1), (transfer.clone(), 9), (Move(1), 21)],
        Return,
    )]);
    let after_transfer = fixture(vec![block(
        &[
            (Init(1), 3),
            (Transfer { from: 1, to: 0 }, 9),
            (Move(1), 27),
        ],
        Return,
    )]);
    let fork = |left_ops: &[(Op, usize)], right_ops: &[(Op, usize)], join_ops: &[(Op, usize)]| {
        fixture(vec![
            block(&[(Init(0), 1)], Branch(1, 2)),
            block(left_ops, Goto(3)),
            block(right_ops, Goto(3)),
            block(join_ops, Return),
        ])
    };
    let mut copyable = straight.clone();
    copyable.types[0] = TypeClass::Copyable;
    for (name, input, expected) in [
        ("transfer and consume destination", straight, "accept"),
        (
            "source consumed by transfer",
            after_transfer,
            "reject MOVE_UNAVAILABLE 1 27..29 none",
        ),
        (
            "destination owned on both branches",
            fork(
                &[(transfer.clone(), 9)],
                &[(transfer.clone(), 17)],
                &[(Move(1), 33)],
            ),
            "accept",
        ),
        (
            "source moved on one branch",
            fork(&[(Move(0), 7)], &[], &[(Move(0), 37)]),
            "reject MOVE_UNAVAILABLE 0 37..39 none",
        ),
        (
            "target occupied on one branch",
            fork(&[], &[(Init(1), 17)], &[(transfer.clone(), 29)]),
            "invalid-graph",
        ),
        (
            "missing successor",
            fixture(vec![block(&[], Goto(1))]),
            "invalid-graph",
        ),
        (
            "first of two independent rejects in source order",
            fixture(vec![block(&[(Move(0), 31), (Move(1), 5)], Return)]),
            "reject MOVE_UNAVAILABLE 1 5..7 none",
        ),
        (
            "an empty source cannot manufacture an occupied destination",
            fixture(vec![block(
                &[(Transfer { from: 0, to: 1 }, 9), (Init(1), 21)],
                Return,
            )]),
            "reject MOVE_UNAVAILABLE 0 9..11 none",
        ),
        (
            "two failed transfers into the same empty slot are source errors",
            fixture(vec![block(
                &[(transfer.clone(), 9), (transfer.clone(), 21)],
                Return,
            )]),
            "reject MOVE_UNAVAILABLE 0 9..11 none",
        ),
        (
            "a maybe-empty source leaves the target maybe-empty",
            fork(
                &[(Move(0), 7)],
                &[],
                &[(transfer.clone(), 39), (Move(1), 21)],
            ),
            "reject MOVE_UNAVAILABLE 1 21..23 none",
        ),
        (
            "the successful transfer path prevents reusing an occupied target",
            fork(
                &[(Move(0), 7)],
                &[],
                &[(transfer.clone(), 19), (transfer.clone(), 29)],
            ),
            "invalid-graph",
        ),
        ("copyable local", copyable, "unsupported"),
    ] {
        assert_eq!(
            python_result(&input, "ownership"),
            expected,
            "Python: {name}"
        );
        assert_eq!(rust_verdict(input), expected, "Rust: {name}");
    }
}

#[test]
fn synchronous_calls_match_borrow_origins_and_normal_return_lifetimes() {
    use Mode::{Inout, Own, Shared};
    for (modes, locals, expected) in [
        (vec![Shared, Shared], vec![1, 1], "accept"),
        (vec![Inout, Shared], vec![1, 0], "accept"),
        (
            vec![Inout, Shared],
            vec![1, 1],
            "reject LOAN_CONFLICT 1 19..20 15..16",
        ),
        (
            vec![Shared, Own],
            vec![1, 1],
            "reject LOAN_CONFLICT 1 19..20 15..16",
        ),
        (
            vec![Own, Shared],
            vec![1, 1],
            "reject LOAN_UNAVAILABLE 1 19..20 none",
        ),
        (vec![Inout], vec![0], "reject LOAN_IMMUTABLE 0 15..16 none"),
    ] {
        let mut b = block(&[(Op::Init(0), 1), (Op::Init(1), 5)], Edge::Return);
        let arguments = locals
            .into_iter()
            .enumerate()
            .map(|(i, local)| {
                let start = 15 + i * 4;
                Argument {
                    local,
                    span: Span {
                        start,
                        end: start + 1,
                    },
                }
            })
            .collect();
        b.statements.push(Statement {
            op: Op::CallUnit {
                callee: 0,
                arguments,
            },
            span: Span { start: 11, end: 22 },
        });
        if expected == "accept" {
            b.statements.push(Statement {
                op: Op::Move(1),
                span: Span { start: 30, end: 31 },
            });
        }
        let mut input = fixture(vec![b]);
        input.callees.push(
            modes
                .into_iter()
                .map(|mode| Parameter { ty: 0, mode })
                .collect(),
        );
        assert_eq!(python_result(&input, "ownership"), expected);
        assert_eq!(rust_verdict(input), expected);
    }
}

#[test]
fn conditional_cleanup_matches_python_paths_owners_and_original_init_sites() {
    // 左臂消费原资源，右臂交给另一声明槽，两臂汇入同一个 Return。
    let mut input = fixture(vec![
        block(&[(Op::Init(0), 1), (Op::Init(1), 4)], Edge::Branch(1, 2)),
        block(&[(Op::Move(0), 10)], Edge::Goto(3)),
        block(&[(Op::Transfer { from: 0, to: 2 }, 20)], Edge::Goto(3)),
        block(&[], Edge::Return),
    ]);
    input.locals.push(Local {
        ty: 0,
        scoped: false,
        mutable: false,
    });
    let expected = "0/1/3 1 0/1\n0/2/3 1 0/1\n0/2/3 2 0/0";
    assert_eq!(python_result(&input, "cleanup"), expected);
    assert_eq!(ownership::check_flow(input.clone()), Ok(()));
    let checked = ownership::analyze(graph::validate(input).unwrap()).unwrap();
    let plan = cleanup::plan(&checked).unwrap();
    let mut actions = Vec::new();
    for (path, drops) in &plan {
        assert_eq!(cleanup::plan_path(&checked, path).unwrap(), *drops);
        let path = path
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join("/");
        for action in drops {
            actions.push(format!(
                "{path} {} {}/{}",
                action.owner, action.resource.block, action.resource.init_index
            ));
        }
    }
    actions.sort();
    assert_eq!(actions.join("\n"), expected);
    assert_eq!(
        plan[&vec![0, 2, 3]]
            .iter()
            .map(|a| a.owner)
            .collect::<Vec<_>>(),
        [2, 1]
    );
}

#[test]
fn cleanup_replay_counts_the_same_reachable_path_prefixes_as_rust() {
    // 十个菱形有 4093 个前缀。相同目标的两条边只延长一块。
    for (prefix, depth, over_budget) in [(3, 10, false), (4, 10, true), (0, 11, true)] {
        let mut blocks = Vec::new();
        for i in 0..prefix {
            blocks.push(block(&[], Edge::Branch(i + 1, i + 1)));
        }
        for _ in 0..depth {
            let i = blocks.len();
            blocks.push(block(&[], Edge::Branch(i + 1, i + 2)));
            blocks.push(block(&[], Edge::Goto(i + 3)));
            blocks.push(block(&[], Edge::Goto(i + 3)));
        }
        blocks.push(block(&[(Op::Init(0), 1)], Edge::Return));
        let mut input = fixture(blocks);
        let python = python_result(&input, "cleanup");
        let checked = ownership::analyze(graph::validate(input.clone()).unwrap()).unwrap();
        if over_budget {
            assert!(matches!(
                cleanup::plan(&checked),
                Err(Failure::Unsupported(_))
            ));
            assert!(
                python == "unsupported PATH_PREFIX_BUDGET",
                "Python returned {} lines",
                python.lines().count()
            );

            input.blocks[0].statements =
                block(&[(Op::Init(0), 1), (Op::Init(0), 3)], Edge::Return).statements;
            assert_eq!(
                python_result(&input, "cleanup"),
                "invalid-graph INIT_OVERWRITE"
            );
            assert!(matches!(
                ownership::analyze(graph::validate(input).unwrap()),
                Err(Failure::Invalid(_))
            ));
        } else {
            let plan = cleanup::plan(&checked).unwrap();
            assert_eq!(plan.len(), 1024);
            let mut expected = Vec::new();
            for (path, actions) in plan {
                let exit = *path.last().unwrap();
                assert_eq!(actions.len(), 1);
                assert_eq!(
                    (
                        actions[0].owner,
                        actions[0].resource.block,
                        actions[0].resource.init_index
                    ),
                    (0, exit, 0)
                );
                let key = path
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join("/");
                expected.push(format!("{key} 0 {exit}/0"));
            }
            expected.sort();
            assert_eq!(python, expected.join("\n"));
        }
    }
}

#[test]
fn overwriting_a_resource_is_an_invalid_graph_in_the_cleanup_profile() {
    let input = fixture(vec![block(
        &[(Op::Init(0), 1), (Op::Init(0), 7)],
        Edge::Return,
    )]);
    assert_eq!(python_result(&input, "ownership"), "accept");
    assert_eq!(
        python_result(&input, "cleanup"),
        "invalid-graph INIT_OVERWRITE"
    );
    assert_eq!(rust_verdict(input), "invalid-graph");
}

#[test]
fn equal_source_sites_choose_the_same_diagnostic_on_either_branch_order() {
    let site = Span { start: 5, end: 7 };
    let borrow = Op::CallUnit {
        callee: 0,
        arguments: vec![Argument {
            local: 0,
            span: site,
        }],
    };
    for edge in [Edge::Branch(1, 2), Edge::Branch(2, 1)] {
        let mut input = fixture(vec![
            block(&[], edge),
            block(&[(Op::Move(0), 5)], Edge::Return),
            block(&[(borrow.clone(), 5)], Edge::Return),
        ]);
        input.callees.push(vec![Parameter {
            ty: 0,
            mode: Mode::Shared,
        }]);
        let expected = "reject LOAN_UNAVAILABLE 0 5..7 none";
        assert_eq!(python_result(&input, "ownership"), expected);
        assert_eq!(rust_verdict(input), expected);
    }
}

#[test]
fn loop_availability_replays_the_pinned_compiler_fixture_locations() {
    enum Body {
        Fresh,
        Consumed,
        Restored,
    }
    use Body::*;
    for (source, body) in [
        (
            include_str!("../../differential_cases/flow-loop-fresh.ko"),
            Fresh,
        ),
        (
            include_str!("../../differential_cases/flow-loop-consumed.ko"),
            Consumed,
        ),
        (
            include_str!("../../differential_cases/flow-loop-restored.ko"),
            Restored,
        ),
    ] {
        // 操作与 CFG 独立手写，源码仅用于取得精确字节区间。
        let site = |context: &str, token: &str| {
            let start = source.find(context).unwrap() + context.find(token).unwrap();
            Span {
                start,
                end: start + token.len(),
            }
        };
        let init = |local, context| Statement {
            op: Op::Init(local),
            span: site(context, "Resource()"),
        };
        let consume = |context: &str, call: &str, arg: &str| Statement {
            op: Op::CallUnit {
                callee: 0,
                arguments: vec![Argument {
                    local: 1,
                    span: site(context, arg),
                }],
            },
            span: site(context, call),
        };
        let mut entry = vec![init(0, "val spare = Resource()")];
        let mut repeat = Vec::new();
        let mut exit = Vec::new();
        if matches!(body, Fresh) {
            repeat.push(init(1, "val fresh = Resource()"));
            repeat.push(consume("        consume(fresh)", "consume(fresh)", "fresh"));
        } else {
            entry.push(init(1, "var owner = Resource()"));
            repeat.push(consume("        consume(owner)", "consume(owner)", "owner"));
            if matches!(body, Restored) {
                repeat.push(init(1, "        owner = Resource()"));
            }
            exit.push(consume("\n    consume(owner)", "consume(owner)", "owner"));
        }
        let head = site("while (flag)", "flag");
        let end = source.rfind('}').unwrap();
        let mut input = fixture(vec![
            Block {
                statements: entry,
                edge: Edge::Goto(1),
                span: head,
            },
            Block {
                statements: vec![],
                edge: Edge::Branch(2, 3),
                span: head,
            },
            Block {
                statements: repeat,
                edge: Edge::Goto(1),
                span: head,
            },
            Block {
                statements: exit,
                edge: Edge::Return,
                span: Span {
                    start: end,
                    end: end + 1,
                },
            },
        ]);
        input.source_len = source.len();
        input.locals[1].mutable = !matches!(body, Fresh);
        input.callees.push(vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]);
        let expected = if matches!(body, Consumed) {
            "reject MOVE_UNAVAILABLE 1 221..226 none"
        } else {
            "accept"
        };
        assert_eq!(python_result(&input, "ownership"), expected);
        assert_eq!(verdict(ownership::check_flow(input)), expected);
    }
}

#[test]
fn overwrite_revealed_only_by_a_backedge_precedes_a_separate_rejection() {
    let input = fixture(vec![
        block(&[], Edge::Branch(1, 2)),
        block(&[(Op::Move(0), 2)], Edge::Return),
        block(&[(Op::Init(1), 20)], Edge::Goto(2)),
    ]);
    assert!(matches!(
        ownership::check_flow(input),
        Err(Failure::Invalid(_))
    ));
}
