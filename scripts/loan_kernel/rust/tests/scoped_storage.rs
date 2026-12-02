#[path = "fixtures/scoped_loop.rs"]
mod scoped_loop;

use koven_offline_kernel::Failure;
use koven_offline_kernel::cleanup::ResourceId;
use koven_offline_kernel::cleanup::trace::{self, Disposition, Event, Instance};
use koven_offline_kernel::input::{Argument, Edge, Mode, Op, Parameter, Statement};
use scoped_loop::{SITE, block, loop_input, path};

#[test]
fn each_iteration_drops_at_the_current_owner_before_the_backedge() {
    let cfg = loop_input();
    let prepared = trace::Replay::new(&cfg).unwrap();
    for rounds in [2, 0, 1, 2] {
        let path = path(rounds);
        let expected: Vec<_> = (1..=rounds)
            .map(|round| Event {
                step: round * 2 - 1,
                statement: 4,
                owner: 1,
                instance: Instance {
                    site: ResourceId {
                        block: 1,
                        init_index: 1,
                    },
                    occurrence: round,
                },
                disposition: Disposition::StorageDead,
            })
            .collect();
        assert_eq!(trace::replay(&cfg, &path), Ok(expected.clone()));
        assert_eq!(prepared.replay(&path).unwrap(), expected);
        assert_eq!(prepared.verify(&path, &expected), Ok(()));
        assert_eq!(trace::verify(&cfg, &path, &expected), Ok(()));
        if rounds == 2 {
            let mut previous_iteration = expected;
            previous_iteration[1].instance = previous_iteration[0].instance;
            assert!(matches!(
                prepared.verify(&path, &previous_iteration),
                Err(Failure::Invalid(_))
            ));
        }
    }
}

#[test]
fn handing_the_transferred_instance_to_an_own_parameter_leaves_neither_slot_to_drop() {
    let mut cfg = loop_input();
    cfg.callees.push(vec![Parameter {
        ty: 0,
        mode: Mode::Own,
    }]);
    cfg.blocks[1].statements.insert(
        4,
        Statement {
            op: Op::CallUnit {
                callee: 0,
                arguments: vec![Argument {
                    local: 1,
                    span: SITE,
                }],
            },
            span: SITE,
        },
    );
    let expected = [Event {
        step: 1,
        statement: 4,
        owner: 1,
        instance: Instance {
            site: ResourceId {
                block: 1,
                init_index: 1,
            },
            occurrence: 1,
        },
        disposition: Disposition::Own { argument: 0 },
    }];
    assert_eq!(trace::replay(&cfg, &path(1)).unwrap(), expected);
}

#[test]
fn conditional_initialization_drops_only_the_instance_on_the_initialized_arm() {
    let mut cfg = loop_input();
    cfg.blocks = vec![
        block([Op::StorageLive(0)], Edge::Branch(1, 2)),
        block([Op::Init(0)], Edge::Goto(2)),
        block([Op::StorageDead(0)], Edge::Return),
    ];
    let expected = [Event {
        step: 2,
        statement: 0,
        owner: 0,
        instance: Instance {
            site: ResourceId {
                block: 1,
                init_index: 0,
            },
            occurrence: 1,
        },
        disposition: Disposition::StorageDead,
    }];
    assert_eq!(trace::replay(&cfg, &[0, 2]), Ok(vec![]));
    assert_eq!(trace::replay(&cfg, &[0, 1, 2]).unwrap(), expected);
}
