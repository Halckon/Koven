//! 同一份类型化输入分别交给 Rust 和 Python，各自与手写的可观察结果比对。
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
                mutable: false,
            },
            Local {
                ty: 0,
                mutable: true,
            },
        ],
        entry: 0,
        blocks,
    }
}

// JSON 只携带枚举标签、布尔值和数字。Python 从这些已解析的字段构造自己的图。
fn fixture_json(input: &Input) -> String {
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
    for block in &input.blocks {
        let mut statements = Vec::new();
        for stmt in &block.statements {
            let op = match &stmt.op {
                Op::CallUnit { callee, arguments } => {
                    let operands = arguments
                        .iter()
                        .map(|a| format!("[{},{},{}]", a.local, a.span.start, a.span.end))
                        .collect::<Vec<_>>();
                    format!("\"CallUnit\",{callee},[{}]", operands.join(","))
                }
                Op::Init(id) => format!("\"Init\",{id}"),
                Op::Move(id) => format!("\"Move\",{id}"),
                Op::Transfer { from, to } => format!("\"Transfer\",{from},{to}"),
            };
            statements.push(format!("[{},{},{}]", stmt.span.start, stmt.span.end, op));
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
        .write_all(fixture_json(input).as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "Python 参考实现运行失败");
    String::from_utf8(result.stdout).unwrap().trim().to_owned()
}

fn rust_verdict(input: Input) -> String {
    match graph::validate(input).and_then(ownership::analyze) {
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
        mutable: false,
    });
    let expected = "0/1/3 1 0/1\n0/2/3 1 0/1\n0/2/3 2 0/0";
    assert_eq!(python_result(&input, "cleanup"), expected);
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
