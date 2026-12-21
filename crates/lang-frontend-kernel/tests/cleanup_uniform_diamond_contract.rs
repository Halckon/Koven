//! SPEC-1149：`cleanup::uniform_returns` 与 `cleanup::conditional_returns` 菱形合流契约。
use lang_frontend_kernel::cleanup::{
    Action, GuardedAction, ResourceId, conditional_returns, uniform_returns,
};
use lang_frontend_kernel::graph::validate;
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::ownership::analyze;

const fn span(start: usize, end: usize) -> Span {
    Span { start, end }
}

const fn rid(block: usize, init_index: usize) -> ResourceId {
    ResourceId { block, init_index }
}

fn stmt(op: Op, start: usize, end: usize) -> Statement {
    Statement {
        op,
        span: span(start, end),
    }
}

fn owned_local() -> Local {
    Local {
        ty: 0,
        scoped: false,
        root: Root::Owned,
        mutable: true,
    }
}

fn block(statements: Vec<Statement>, edge: Edge, start: usize, end: usize) -> Block {
    Block {
        statements,
        edge,
        span: span(start, end),
    }
}

#[test]
fn shared_pre_branch_init_produces_always_action_in_both_uniform_and_conditional() {
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local()],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block(vec![stmt(Op::Init(0), 1, 5)], Edge::Branch(1, 2), 0, 10),
            block(vec![], Edge::Goto(3), 10, 20),
            block(vec![], Edge::Goto(3), 20, 30),
            block(vec![], Edge::Return, 30, 40),
        ],
    };
    let checked = analyze(validate(input).unwrap()).unwrap();
    let expected = Action {
        owner: 0,
        resource: rid(0, 0),
    };
    assert_eq!(
        uniform_returns(&checked).unwrap().get(&3).unwrap(),
        &[expected]
    );
    assert_eq!(
        conditional_returns(&checked).unwrap().get(&3).unwrap(),
        &[GuardedAction::Always(expected)]
    );
}

#[test]
fn single_arm_init_yields_if_owned_and_is_rejected_by_uniform_returns() {
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local()],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block(vec![], Edge::Branch(1, 2), 0, 10),
            block(vec![stmt(Op::Init(0), 11, 15)], Edge::Goto(3), 10, 20),
            block(vec![], Edge::Goto(3), 20, 30),
            block(vec![], Edge::Return, 30, 40),
        ],
    };
    let checked = analyze(validate(input).unwrap()).unwrap();
    assert!(uniform_returns(&checked).is_err());
    assert_eq!(
        conditional_returns(&checked).unwrap().get(&3).unwrap(),
        &[GuardedAction::IfOwned(Action {
            owner: 0,
            resource: rid(1, 0),
        })]
    );
}

#[test]
fn distinct_arm_inits_are_rejected_by_both_uniform_and_conditional_returns() {
    let input = Input {
        source_len: 100,
        types: vec![TypeClass::LexicalResource],
        locals: vec![owned_local()],
        callees: vec![],
        entry: 0,
        blocks: vec![
            block(vec![], Edge::Branch(1, 2), 0, 10),
            block(vec![stmt(Op::Init(0), 11, 15)], Edge::Goto(3), 10, 20),
            block(vec![stmt(Op::Init(0), 21, 25)], Edge::Goto(3), 20, 30),
            block(vec![], Edge::Return, 30, 40),
        ],
    };
    let checked = analyze(validate(input).unwrap()).unwrap();
    assert!(uniform_returns(&checked).is_err());
    assert!(conditional_returns(&checked).is_err());
}
