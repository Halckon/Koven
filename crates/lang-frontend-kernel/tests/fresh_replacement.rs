//! 新实例替换：合流后与循环内重复替换时，只回收仍属于目标的旧实例；替换要求槽已打开，初始化仍要求槽为空。
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::cleanup::trace::{self, Disposition, Event, Instance};
use lang_frontend_kernel::cleanup::{self, Action, ResourceId};
use lang_frontend_kernel::input::{
    Block, Edge, Input, Local, Op, Root, Span, Statement, TypeClass,
};
use lang_frontend_kernel::{graph, ownership};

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

fn input(blocks: Vec<Block>) -> Input {
    Input {
        source_len: SITE.end,
        types: vec![TypeClass::LexicalResource],
        locals: vec![
            Local {
                ty: 0,
                mutable: true,
                scoped: false,
                root: Root::Owned
            };
            2
        ],
        callees: vec![],
        entry: 0,
        blocks,
    }
}

fn site(block: usize, init_index: usize) -> ResourceId {
    ResourceId { block, init_index }
}

fn event(
    step: usize,
    statement: usize,
    owner: usize,
    site: ResourceId,
    occurrence: usize,
    disposition: Disposition,
) -> Event {
    Event {
        step,
        statement,
        owner,
        instance: Instance { site, occurrence },
        disposition,
    }
}

#[test]
fn replacement_after_a_join_reclaims_only_the_instance_that_still_belongs_to_the_target() {
    use Disposition::{Overwrite, Return};
    let cfg = input(vec![
        block([Op::Init(0)], Edge::Branch(1, 2)),
        block([Op::Transfer { from: 0, to: 1 }], Edge::Goto(2)),
        block([Op::ReplaceFresh(0)], Edge::Return),
    ]);
    let old = site(0, 0);
    let new = site(2, 0);
    let kept = [0, 2];
    let handed_off = [0, 1, 2];
    assert_eq!(
        trace::replay(&cfg, &kept).unwrap(),
        [
            event(1, 0, 0, old, 1, Overwrite),
            event(1, 1, 0, new, 1, Return),
        ]
    );
    assert_eq!(
        trace::replay(&cfg, &handed_off).unwrap(),
        [
            event(2, 1, 1, old, 1, Return),
            event(2, 1, 0, new, 1, Return),
        ]
    );
    let checked = ownership::analyze(graph::validate(cfg).unwrap()).unwrap();
    let exit = [Action {
        owner: 0,
        resource: new,
    }];
    assert_eq!(cleanup::plan_path(&checked, &kept).unwrap(), exit);
    let all_exits = cleanup::plan(&checked).unwrap();
    assert_eq!(all_exits[kept.as_slice()], exit);
    assert_eq!(cleanup::verify(&checked, &all_exits), Ok(()));
}

#[test]
fn repeated_execution_of_one_replacement_site_drops_the_previous_iteration() {
    use Disposition::{Overwrite, Return};
    let cfg = input(vec![
        block([Op::Init(0)], Edge::Goto(1)),
        block([Op::ReplaceFresh(0)], Edge::Branch(1, 2)),
        block([], Edge::Return),
    ]);
    let expected = [
        event(1, 0, 0, site(0, 0), 1, Overwrite),
        event(2, 0, 0, site(1, 0), 1, Overwrite),
        event(3, 0, 0, site(1, 0), 2, Return),
    ];
    let path = [0, 1, 1, 2];
    assert_eq!(trace::replay(&cfg, &path).unwrap(), expected);
    assert!(matches!(
        trace::verify(&cfg, &path, &expected[1..]),
        Err(Failure::Invalid(_))
    ));
}

#[test]
fn invalid_replacement_targets_are_rejected_even_off_path() {
    for (local, mutable) in [(2, true), (0, false)] {
        let mut cfg = input(vec![
            block([], Edge::Return),
            block([Op::ReplaceFresh(local)], Edge::Return),
        ]);
        cfg.locals[0].mutable = mutable;
        assert!(matches!(
            graph::validate(cfg.clone()),
            Err(Failure::Invalid(_))
        ));
        assert!(matches!(
            ownership::check_flow(cfg),
            Err(Failure::Invalid(_))
        ));
    }
}

#[test]
fn replacement_requires_open_storage_and_init_still_requires_an_empty_slot() {
    let mut cfg = input(vec![block([Op::ReplaceFresh(0)], Edge::Return)]);
    cfg.locals[0].scoped = true;
    assert!(matches!(
        ownership::check_flow(cfg.clone()),
        Err(Failure::Invalid(_))
    ));
    cfg.blocks = vec![block(
        [Op::StorageLive(0), Op::ReplaceFresh(0), Op::StorageDead(0)],
        Edge::Return,
    )];
    assert_eq!(
        trace::replay(&cfg, &[0]).unwrap(),
        [event(0, 2, 0, site(0, 1), 1, Disposition::StorageDead)]
    );
    let cfg = input(vec![block(
        [Op::ReplaceFresh(0), Op::Init(0)],
        Edge::Return,
    )]);
    assert!(matches!(
        ownership::analyze(graph::validate(cfg).unwrap()),
        Err(Failure::Invalid(_))
    ));
}
