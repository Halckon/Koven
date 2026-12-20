//! 闭包逃逸（剩余分组 7）。Guide 07：携带借用捕获的闭包值（borrowed closure，含捕获它的 move
//! closure）不得 return 或交给 Value 形参，违反时 L0137。`Op::Escape` 是这样一次交付的检查点：
//! 先要求承载值的局部可用（前端同一位置先报 L0131），再拒绝为 CLOSURE_ESCAPE；不改变可用性，
//! 之后的交付照常。只有 `check_flow` 接纳它。宿主负责识别借用闭包与逃逸位置。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::graph;
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Field, FieldAccess, FieldPlace, Input, Local, Op, Root, Span, Statement,
    TypeClass,
};
use lang_frontend_kernel::ownership::{check_flow, linear_diagnostics};

fn escape(start: usize) -> Op {
    Op::Escape(Argument {
        local: 0,
        span: Span {
            start,
            end: start + 3,
        },
        field: None,
        element: None,
        receiver: false,
        name: None,
    })
}

/// 局部 0 入口初始化后依次执行 `ops`；第 i 条语句的区间为 `[10(i+1), 10(i+1)+9)`。
fn input(ops: Vec<Op>) -> Input {
    let statements = std::iter::once(Statement {
        op: Op::Init(0),
        span: Span { start: 0, end: 9 },
    })
    .chain(ops.into_iter().enumerate().map(|(index, op)| Statement {
        op,
        span: Span {
            start: 10 * (index + 1),
            end: 10 * (index + 1) + 9,
        },
    }))
    .collect();
    Input {
        source_len: 200,
        types: vec![TypeClass::PureMoveOnly],
        locals: vec![Local {
            ty: 0,
            mutable: false,
            scoped: false,
            root: Root::Owned,
        }],
        callees: Vec::new(),
        entry: 0,
        blocks: vec![Block {
            statements,
            edge: Edge::Return,
            span: Span { start: 0, end: 200 },
        }],
    }
}

fn verdict(input: Input) -> Option<(&'static str, usize)> {
    match check_flow(input) {
        Ok(()) => None,
        Err(Failure::Reject { code, span, .. }) => Some((code, span.start)),
        Err(other) => panic!("{other:?}"),
    }
}

#[test]
fn an_escaping_closure_is_rejected() {
    // `fun f(n: Int): () -> Int { val g = { n }; return g }`：L0137 `g`。
    assert_eq!(
        verdict(input(vec![escape(11), Op::Move(0)])),
        Some(("CLOSURE_ESCAPE", 11))
    );
}

#[test]
fn an_unavailable_closure_is_reported_first() {
    // `val g = { n }; keepf(g); keepf(g)`：第二次交付处前端先报 L0131 再报 L0137。
    assert_eq!(
        verdict(input(vec![Op::Move(0), escape(21)])),
        Some(("MOVE_UNAVAILABLE", 21))
    );
}

#[test]
fn an_unreachable_escape_is_not_checked() {
    // `fun f(n: Int) { return; keepf({ n }) }`：前端接受。
    let mut input = input(Vec::new());
    input.blocks.push(Block {
        statements: vec![Statement {
            op: escape(51),
            span: Span { start: 50, end: 59 },
        }],
        edge: Edge::Return,
        span: Span { start: 50, end: 60 },
    });
    assert_eq!(verdict(input), None);
}

#[test]
fn other_entries_do_not_accept_escapes() {
    let input = input(vec![escape(11)]);
    assert!(matches!(
        linear_diagnostics(&input),
        Err(Failure::Unsupported(_))
    ));
    let mut lexical = input;
    lexical.types[0] = TypeClass::LexicalResource;
    assert!(matches!(
        graph::validate(lexical),
        Err(Failure::Unsupported(_))
    ));
}

#[test]
fn an_escape_carries_a_whole_local() {
    // 带 receiver 标志或字段的逃逸都是无效输入。
    let field = FieldPlace {
        field: Field {
            owner: 0,
            ty: 0,
            span: Span { start: 1, end: 5 },
        },
        access: FieldAccess::ReadOnly,
    };
    for edit in [
        (|place: &mut Argument, _| place.receiver = true) as fn(&mut Argument, FieldPlace),
        |place, field| place.field = Some(field),
    ] {
        let mut op = escape(11);
        if let Op::Escape(place) = &mut op {
            edit(place, field);
        }
        assert!(matches!(
            check_flow(input(vec![op])),
            Err(Failure::Invalid(_))
        ));
    }
}
