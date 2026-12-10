//! 将手写中立图的每条正常出口轨迹与 nested-lexical-exits.ko 的原生观测对照。
use koven_offline_kernel::cleanup::trace::{self, Disposition};
use koven_offline_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};

const SITE: Span = Span { start: 0, end: 1 };
const NAMES: [&str; 6] = ["root", "a", "b", "c", "d", "tail"];

fn block(ops: Vec<Op>, edge: Edge) -> Block {
    Block {
        statements: ops
            .into_iter()
            .map(|op| Statement { op, span: SITE })
            .collect(),
        edge,
        span: SITE,
    }
}

fn input() -> Input {
    use Op::{Init, StorageDead as Close, StorageLive as Open};
    Input {
        source_len: 1,
        types: vec![TypeClass::LexicalResource],
        locals: (0..NAMES.len())
            .map(|id| Local {
                ty: 0,
                mutable: false,
                scoped: id != 0,
                root: Root::Owned,
            })
            .collect(),
        callees: vec![],
        entry: 0,
        blocks: vec![
            block(
                vec![
                    Init(0),
                    Open(1),
                    Init(1),
                    Open(2),
                    Init(2),
                    Open(3),
                    Init(3),
                    Open(4),
                    Init(4),
                ],
                Edge::Branch(1, 2),
            ),
            // 提前返回跳过后续声明，退出两层 block；root 在函数返回时清理。
            block(vec![Close(4), Close(3), Close(2), Close(1)], Edge::Return),
            block(vec![Close(4), Close(3), Open(5), Init(5)], Edge::Goto(3)),
            block(vec![Close(5), Close(2), Close(1)], Edge::Goto(4)),
            block(vec![], Edge::Return),
        ],
    }
}

fn observed(cfg: &Input) -> Vec<&'static str> {
    let mut output = Vec::new();
    for path in [&[0, 2, 3, 4][..], &[0, 1]] {
        let events = trace::replay(cfg, path).unwrap();
        let mut events = events.iter().peekable();
        for (step, &id) in path.iter().enumerate() {
            // 样例中的 println 位于各自块的资源操作之前。
            if let Some(marker) = [
                None,
                Some("early"),
                Some("fallthrough"),
                Some("after-inner"),
                Some("after-outer"),
            ][id]
            {
                output.push(marker);
            }
            while let Some(event) = events.next_if(|event| event.step == step) {
                let site = event.instance.site;
                let Op::Init(resource) = cfg.blocks[site.block].statements[site.init_index].op
                else {
                    panic!("实例必须指向构造点");
                };
                assert_eq!((event.owner, event.instance.occurrence), (resource, 1));
                match event.disposition {
                    Disposition::StorageDead => assert!(
                        matches!(cfg.blocks[id].statements[event.statement].op, Op::StorageDead(owner) if owner == resource)
                    ),
                    Disposition::Return => {
                        assert_eq!(resource, 0);
                        assert_eq!(event.statement, cfg.blocks[id].statements.len());
                        assert!(matches!(cfg.blocks[id].edge, Edge::Return));
                    }
                    other => panic!("样例出现意外交付 {other:?}"),
                }
                output.push(NAMES[resource]);
            }
        }
        assert!(events.next().is_none());
    }
    output
}

#[test]
fn nested_normal_and_early_exits_match_the_native_observation_points() {
    let native: Vec<_> = include_str!("../../differential_cases/nested-lexical-exits.stdout")
        .lines()
        .collect();
    let mut cfg = input();
    assert_eq!(observed(&cfg), native);
    // 合法的存储开闭也可能给错词法次序：交换提前返回路径的内层关闭点应当能被独立原生输出发现。
    cfg.blocks[1].statements.swap(0, 1);
    assert_ne!(observed(&cfg), native);
}
