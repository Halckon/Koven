//! 根能力（字段级 place 提案 K0）：Inout 形参槽（Exclusive）与 Borrow 形参槽（Shared）绑定调用者的
//! place，不能移出其中的 MoveOnly 值（Guide 10，前端 L0133）。拒绝由内核给出，被拒绝的移出视为
//! 未发生；共享与独占使用沿用原有判定。其余基于流的分析不表达这两类根。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::trace;
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::{analyze, check_flow, linear_diagnostics};

const fn span(start: usize) -> Span {
    Span {
        start,
        end: start + 1,
    }
}

fn argument(local: usize, at: usize) -> Argument {
    Argument {
        local,
        span: span(at),
        field: None,
        element: None,
        receiver: false,
        name: None,
    }
}

/// 槽 0 的根能力由用例给出，槽 1 是普通可变局部；入口各初始化一次。
fn input(root: Root, ops: &[(Op, usize)]) -> Input {
    let local = |root, mutable| Local {
        ty: 0,
        mutable,
        scoped: false,
        root,
    };
    let mut statements = vec![
        Statement {
            op: Op::Init(0),
            span: span(1),
        },
        Statement {
            op: Op::Init(1),
            span: span(2),
        },
    ];
    statements.extend(ops.iter().map(|(op, at)| Statement {
        op: op.clone(),
        // 语句区间须覆盖其实参区间。
        span: Span {
            start: *at,
            end: *at + 9,
        },
    }));
    Input {
        source_len: 100,
        types: vec![TypeClass::PureMoveOnly],
        locals: vec![local(root, root != Root::Shared), local(Root::Owned, true)],
        callees: [Mode::Own, Mode::Shared, Mode::Inout]
            .into_iter()
            .map(|mode| vec![Parameter { ty: 0, mode }])
            .collect(),
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: span(0),
        }],
    }
}

fn call(callee: usize, local: usize, at: usize) -> Op {
    Op::CallUnit {
        reserved_receiver: false,
        callee,
        arguments: vec![argument(local, at)],
    }
}

fn verdict(root: Root, ops: &[(Op, usize)]) -> Option<(&'static str, usize)> {
    match check_flow(input(root, ops)) {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start)),
        Err(other) => panic!("{other:?}"),
    }
}

#[test]
fn moves_out_of_exclusive_or_shared_roots_are_rejected() {
    let moves = [
        (Op::Move(0), 10),
        (call(0, 0, 11), 10),
        (Op::Transfer { from: 0, to: 1 }, 10),
        (
            Op::ReplaceFrom {
                source: argument(0, 11),
                to: 1,
            },
            10,
        ),
    ];
    for root in [Root::Exclusive, Root::Shared] {
        for (op, at) in &moves {
            // Transfer 的目标须为空，先移走槽 1。
            let ops = [(Op::Move(1), 5), (op.clone(), *at)];
            let at = match op {
                Op::CallUnit { .. } | Op::ReplaceFrom { .. } => 11,
                _ => 10,
            };
            assert_eq!(
                verdict(root, &ops),
                Some(("MOVE_BORROWED", at)),
                "{root:?} {op:?}"
            );
        }
    }
    // 同样的移出在 Owned 根上成立。
    for (op, at) in &moves {
        let ops = [(Op::Move(1), 5), (op.clone(), *at)];
        assert_eq!(verdict(Root::Owned, &ops), None, "{op:?}");
    }
}

#[test]
fn a_rejected_move_does_not_empty_the_root() {
    // 被拒绝的移出视为未发生。循环体先共享使用、后移出：若移出生效，回边上的共享使用会以更小的
    // 区间报告不可用；实际首个诊断仍是移出本身。
    for (root, mover, at) in [
        (Root::Exclusive, Op::Move(0), 20),
        (Root::Shared, Op::Move(0), 20),
        (Root::Exclusive, call(0, 0, 21), 21),
        (Root::Shared, call(0, 0, 21), 21),
    ] {
        let mut looped = input(root, &[(call(1, 0, 11), 10), (mover, 20)]);
        let body = looped.blocks[0].statements.split_off(2);
        looped.blocks[0].edge = Edge::Goto(1);
        looped.blocks.push(Block {
            statements: body,
            edge: Edge::Branch(1, 2),
            span: span(0),
        });
        looped.blocks.push(Block {
            statements: Vec::new(),
            edge: Edge::Return,
            span: span(0),
        });
        let verdict = match check_flow(looped) {
            Err(Failure::Reject { code, span, .. }) => Some((code, span.start)),
            other => panic!("{other:?}"),
        };
        assert_eq!(verdict, Some(("MOVE_BORROWED", at)), "{root:?}");
    }
}

#[test]
fn shared_and_exclusive_uses_follow_the_root_capability() {
    // Exclusive 根：共享、独占使用与整值替换都成立。
    let assign = Op::ReplaceFrom {
        source: argument(1, 31),
        to: 0,
    };
    let ops = [(call(1, 0, 11), 10), (call(2, 0, 21), 20), (assign, 30)];
    assert_eq!(verdict(Root::Exclusive, &ops), None);
    // Shared 根：共享使用成立，独占使用不可变。
    assert_eq!(verdict(Root::Shared, &[(call(1, 0, 11), 10)]), None);
    assert_eq!(
        verdict(Root::Shared, &[(call(2, 0, 11), 10)]),
        Some(("LOAN_IMMUTABLE", 11))
    );
}

#[test]
fn root_capability_must_match_mutability_and_lifetime() {
    // Exclusive 须可变，Shared 须不可变，两者都是入口开放的根槽。
    for (root, mutable, scoped) in [
        (Root::Exclusive, false, false),
        (Root::Shared, true, false),
        (Root::Exclusive, true, true),
        (Root::Shared, false, true),
    ] {
        let mut input = input(Root::Owned, &[]);
        input.locals[0] = Local {
            ty: 0,
            mutable,
            scoped,
            root,
        };
        // 能力校验属于所有入口共用的结构校验。
        assert!(
            matches!(graph::validate(input.clone()), Err(Failure::Invalid(_))),
            "{root:?} mutable={mutable} scoped={scoped}"
        );
        assert!(
            matches!(check_flow(input), Err(Failure::Invalid(_))),
            "{root:?} mutable={mutable} scoped={scoped}"
        );
    }
}

#[test]
fn other_flow_analyses_do_not_express_borrowed_roots() {
    for root in [Root::Exclusive, Root::Shared] {
        // 无环清理链路（`graph::validate` → `analyze` → 清理计划）同样不得把借用根当作拥有的资源析构。
        let mut lexical = input(root, &[]);
        lexical.types = vec![TypeClass::LexicalResource];
        assert!(
            matches!(
                graph::validate(lexical.clone()).and_then(analyze),
                Err(Failure::Unsupported(_))
            ),
            "{root:?}"
        );
        lexical.locals[0].root = Root::Owned;
        assert!(graph::validate(lexical).and_then(analyze).is_ok());
        let input = input(root, &[(call(1, 0, 11), 10)]);
        assert!(
            matches!(trace::all_returns(&input), Err(Failure::Unsupported(_))),
            "{root:?}"
        );
        assert!(
            matches!(linear_diagnostics(&input), Err(Failure::Unsupported(_))),
            "{root:?}"
        );
    }
}

#[test]
fn binding_an_own_parameter_from_a_borrowed_root_is_rejected() {
    // `BindOwn` 的目标须是刚开放的不可变词法槽：在槽 2 上开放、交付并关闭。
    for root in [Root::Exclusive, Root::Shared] {
        let mut bound = input(
            root,
            &[
                (Op::StorageLive(2), 9),
                (Op::BindOwn { from: 0, to: 2 }, 10),
                (Op::StorageDead(2), 30),
            ],
        );
        bound.locals.push(Local {
            ty: 0,
            mutable: false,
            scoped: true,
            root: Root::Owned,
        });
        let verdict = match check_flow(bound) {
            Err(Failure::Reject { code, span, .. }) => Some((code, span.start)),
            other => panic!("{other:?}"),
        };
        assert_eq!(verdict, Some(("MOVE_BORROWED", 10)), "{root:?}");
    }
}
