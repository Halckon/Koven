//! 重放 loop-resource-handoffs.ko 的资源操作。手写 CFG 使用单字节合成区间。
use lang_frontend_kernel::cleanup::ResourceId;
use lang_frontend_kernel::cleanup::trace::{Disposition, Replay};
use lang_frontend_kernel::input::{
    Argument, Block, Edge, Input, Local, Mode, Op, Parameter, Root, Span, Statement, TypeClass,
};

const SITE: Span = Span { start: 0, end: 1 };

fn block(ops: impl IntoIterator<Item = Op>, edge: Edge) -> Block {
    Block {
        statements: ops
            .into_iter()
            .map(|op| Statement { op, span: SITE })
            .collect(),
        edge,
        span: SITE,
    }
}

fn observe_cfg() -> Input {
    Input {
        source_len: SITE.end,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                scoped: false,
                root: Root::Owned,
                mutable: false
            };
            3
        ],
        callees: vec![vec![Parameter {
            ty: 0,
            mode: Mode::Own,
        }]],
        entry: 0,
        blocks: vec![
            block([Op::Init(0)], Edge::Goto(1)),
            block([], Edge::Branch(2, 3)),
            block(
                [
                    Op::Init(1),
                    Op::Transfer { from: 1, to: 2 },
                    Op::CallUnit {
                        reserved_receiver: false,
                        callee: 0,
                        arguments: vec![Argument {
                            local: 2,
                            span: SITE,
                            field: None,
                            element: None,
                            receiver: false,
                            name: None,
                        }],
                    },
                ],
                Edge::Goto(1),
            ),
            block([], Edge::Return),
        ],
    }
}

fn main() {
    let cfg = observe_cfg();
    let checked = Replay::new(&cfg).expect("样例整图通过所有权检查");
    for rounds in 0..=2 {
        let mut path = vec![0, 1];
        for _ in 0..rounds {
            path.extend([2, 1]);
        }
        path.push(3);
        let events = checked.replay(&path).expect("样例路径可重放");
        assert_eq!(events.len(), rounds + 1);
        for event in events {
            let occurrence = event.instance.occurrence;
            match (event.instance.site, event.disposition) {
                (
                    ResourceId {
                        block: 2,
                        init_index: 0,
                    },
                    Disposition::Own { argument: 0 },
                ) => {
                    assert_eq!((path[event.step], event.statement, event.owner), (2, 2, 2));
                    assert_eq!(event.step, 2 * occurrence);
                    // 本例 sink 打印并在返回时析构该形参，随后 observe 打印 back。
                    let id = occurrence;
                    println!("took\n{id}\ndrop\n{id}\nback");
                }
                (
                    ResourceId {
                        block: 0,
                        init_index: 0,
                    },
                    Disposition::Return,
                ) => {
                    assert_eq!((path[event.step], event.statement, event.owner), (3, 0, 0));
                    assert_eq!(occurrence, 1);
                    // observe 在返回前打印 exit，spare 的构造参数是 0。
                    println!("exit\ndrop\n0");
                }
                _ => panic!("样例出现未知资源事件 {event:?}"),
            }
        }
    }
}
