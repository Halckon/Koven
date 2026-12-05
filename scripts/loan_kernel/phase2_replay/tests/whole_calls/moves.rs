//! #518 的诊断位置从实际 .ko 读取，局部身份来自同一份 Phase 2 快照。
use super::{site, whole_call_input::project_moves};
use koven_offline_kernel::Failure;
use koven_offline_kernel::input::{Edge, Op, TypeClass};
use koven_offline_kernel::ownership::{check_flow, unique_prior_move};

const STRAIGHT: &str = include_str!("../../../differential_cases/move-to-local.ko");
const STRAIGHT_ERR: &str = include_str!("../../../differential_cases/use-after-move.ko");
const BRANCH: &str = include_str!("../../../differential_cases/move-other-owner-before-join.ko");
const BRANCH_ERR: &str = include_str!("../../../differential_cases/use-after-conditional-move.ko");
const LOOP: &str = include_str!("../../../differential_cases/fresh-owner-on-loop-backedge.ko");
const LOOP_ERR: &str = include_str!("../../../differential_cases/use-after-loop-backedge.ko");

#[test]
fn three_pairs_replay_the_current_and_prior_move_at_the_original_koven_bytes() {
    for (source, expected) in [
        (STRAIGHT, None),
        (STRAIGHT_ERR, Some((123, 103))),
        (BRANCH, None),
        (BRANCH_ERR, Some((194, 168))),
        (LOOP, None),
        (LOOP_ERR, Some((200, 200))),
    ] {
        let graph = project_moves(source, "transfer").unwrap();
        assert!(
            graph
                .locals
                .iter()
                .all(|l| graph.types[l.ty] == TypeClass::PureMoveOnly)
        );
        let prior = unique_prior_move(&graph).unwrap();
        let flow = check_flow(graph);
        if let Some((at, cause)) = expected {
            assert_eq!(&source[at..at + 8], "original");
            assert_eq!(&source[cause..cause + 8], "original");
            assert_eq!(
                flow,
                Err(Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    local: 0,
                    span: site(at, at + 8),
                    conflict: None
                })
            );
            assert_eq!(prior, Some(site(cause, cause + 8)));
        } else {
            assert_eq!(flow, Ok(()));
            assert_eq!(prior, None);
        }
    }
}

#[test]
fn a_loop_opens_body_storage_each_iteration_and_closes_it_before_the_backedge() {
    let graph = project_moves(LOOP_ERR, "transfer").unwrap();
    assert_eq!(
        graph.locals.iter().map(|l| l.scoped).collect::<Vec<_>>(),
        [false, false, true, true]
    );
    let Edge::Goto(head) = graph.blocks[graph.entry].edge else {
        panic!("missing loop header")
    };
    let Edge::Branch(body, exit) = graph.blocks[head].edge else {
        panic!("missing guard")
    };
    assert!(matches!(graph.blocks[body].edge,Edge::Goto(target) if target==head));
    assert!(matches!(graph.blocks[exit].edge, Edge::Return));
    let mut markers = Vec::new();
    for statement in &graph.blocks[body].statements {
        let (opening, local) = match statement.op {
            Op::StorageLive(l) => (true, l),
            Op::StorageDead(l) => (false, l),
            _ => continue,
        };
        let span = statement.span;
        markers.push((opening, local, &LOOP_ERR[span.start..span.end], span));
    }
    let fresh = LOOP_ERR.find("val fresh").unwrap() + 4;
    let moved = LOOP_ERR.find("val moved").unwrap() + 4;
    assert_eq!(
        markers,
        [
            (true, 2, "fresh", site(fresh, fresh + 5)),
            (true, 3, "moved", site(moved, moved + 5)),
            (false, 3, "}", site(213, 214)),
            (false, 2, "}", site(213, 214)),
        ]
    );
}

#[test]
fn a_shadowed_loop_binding_has_a_distinct_slot_and_utf8_preserves_diagnostic_bytes() {
    let source = LOOP_ERR.replace("val fresh =", "val original =");
    let graph = project_moves(&source, "transfer").unwrap();
    assert_eq!(unique_prior_move(&graph), Ok(None));
    assert_eq!(check_flow(graph), Ok(()));
    let prefix = "// 来源🙂\n";
    let graph = project_moves(&format!("{prefix}{LOOP_ERR}"), "transfer").unwrap();
    let lo = prefix.len() + 200;
    assert_eq!(unique_prior_move(&graph), Ok(Some(site(lo, lo + 8))));
    assert_eq!(
        check_flow(graph),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: site(lo, lo + 8),
            conflict: None
        })
    );
}

#[test]
fn a_second_failure_at_return_does_not_justify_a_single_prior_cause() {
    let source = LOOP_ERR.replace("return output", "return original");
    let graph = project_moves(&source, "transfer").unwrap();
    assert_eq!(unique_prior_move(&graph), Ok(None));
    assert_eq!(
        check_flow(graph),
        Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 0,
            span: site(200, 208),
            conflict: None
        })
    );
}

#[test]
fn only_the_true_arm_transfers_the_other_owner_before_the_shared_return() {
    let graph = project_moves(BRANCH, "transfer").unwrap();
    let Edge::Goto(head) = graph.blocks[graph.entry].edge else {
        panic!("missing branch header")
    };
    let Edge::Branch(body, join) = graph.blocks[head].edge else {
        panic!("missing branch")
    };
    assert!(matches!(graph.blocks[body].edge, Edge::Goto(target) if target == join));
    let span = graph.blocks[head].span;
    assert_eq!(&BRANCH[span.start..span.end], "flag");
    let arm: Vec<_> = graph.blocks[body]
        .statements
        .iter()
        .map(|s| &s.op)
        .collect();
    assert!(matches!(
        &arm[..],
        [
            Op::StorageLive(2),
            Op::Transfer { from: 1, to: 2 },
            Op::StorageDead(2)
        ]
    ));
    assert!(matches!(graph.blocks[join].edge, Edge::Return));
    assert!(matches!(graph.blocks[join].statements[..], [ref s] if matches!(s.op, Op::Move(0))));
}

#[test]
fn mutable_bindings_remain_outside_the_move_only_projection() {
    for source in [
        STRAIGHT.replace("val original =", "var original ="),
        BRANCH.replace("val moved =", "var moved ="),
    ] {
        super::host::with_source(&source, |_, _, _| Ok(())).unwrap();
        assert!(project_moves(&source, "transfer").is_err(), "{source}");
    }
}

#[test]
fn unsupported_guards_and_extra_body_effects_do_not_disappear_from_the_graph() {
    for source in [
        BRANCH.replace("if (flag)", "if (true)"),
        BRANCH.replace(
            "val moved = unrelated",
            "val moved = unrelated\n        println(\"extra\")",
        ),
    ] {
        super::host::with_source(&source, |_, _, _| Ok(())).unwrap();
        assert!(project_moves(&source, "transfer").is_err());
    }
}

#[test]
fn a_lexical_resource_cannot_be_relabelled_as_a_pure_move() {
    let source = STRAIGHT.replace(
        "class Resource(val id: Int)",
        "class Resource(val id: Int) { deinit() {} }",
    );
    super::host::with_source(&source, |_, _, _| Ok(())).unwrap();
    assert!(project_moves(&source, "transfer").is_err());
}
