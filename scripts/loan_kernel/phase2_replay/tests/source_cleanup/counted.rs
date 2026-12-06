use super::{cleanup_input::counted_from_source as project, host};
#[path = "counted/branches.rs"]
mod branches;
#[path = "counted/diagnostics.rs"]
mod diagnostics;
use koven_offline_kernel::{
    Failure,
    cleanup::{
        FlagWrite, ResourceId, flow_flags,
        trace::{self, Disposition, Disposition::*},
    },
    input::{Input, Span},
    ownership::unique_prior_move,
};

const SOURCE: &str = r#"class Resource(val name: String) {
    deinit() { println(this.name) }
}

fun consume(own resource: Resource): Unit {
    println("consume")
}

fun observe(limit: Int): Unit {
    var original = Resource("original")
    var round: Int = 0
    while (round < limit) {
        round = round + 1
        original = Resource("next")
    }
}

fun main(): Unit {
    observe(0)
    observe(1)
    observe(2)
}
"#;
const REPLACE: &str = "original = Resource(\"next\")";
const INITIAL: ResourceId = ResourceId {
    block: 0,
    init_index: 0,
};
const NEXT: ResourceId = ResourceId {
    block: 2,
    init_index: 0,
};

fn path(rounds: usize) -> Vec<usize> {
    let mut blocks = vec![0, 1];
    for _ in 0..rounds {
        blocks.extend([2, 1]);
    }
    blocks.push(3);
    blocks
}

// 每条路径依次处置初值和每轮的新实例，包括从同一构造点再次创建的实例。
fn check_paths(input: &Input, next: ResourceId, expected: [&[Disposition]; 3]) {
    let replay = trace::Replay::new(input).unwrap();
    for (rounds, dispositions) in expected.into_iter().enumerate() {
        let events = replay.replay(&path(rounds)).unwrap();
        assert_eq!(events.len(), dispositions.len());
        for (i, (event, disposition)) in events.iter().zip(dispositions).enumerate() {
            assert_eq!(event.owner, 0);
            assert_eq!(event.disposition, *disposition);
            assert_eq!(event.instance.site, if i == 0 { INITIAL } else { next });
            assert_eq!(event.instance.occurrence, i.max(1));
        }
    }
}

#[test]
fn repeated_construction_has_two_static_origins_and_distinct_instances() {
    let input = project(SOURCE, "observe").unwrap();
    let plan = flow_flags(&input).unwrap();
    let old = &plan.overwrites[&(2, 0)];
    assert!(old.always_owned);
    assert_eq!(old.origins, [INITIAL, NEXT].into());
    assert_eq!(plan.returns[&3], std::slice::from_ref(old));
    assert!(plan.flags.is_empty() && plan.writes.is_empty());
    check_paths(
        &input,
        NEXT,
        [
            &[Return],
            &[Overwrite, Return],
            &[Overwrite, Overwrite, Return],
        ],
    );
}

#[test]
fn moving_before_or_inside_the_loop_reverses_which_visit_needs_cleanup() {
    let before = SOURCE.replace("var round", "consume(original)\n    var round");
    let tail = SOURCE.replace(REPLACE, &format!("{REPLACE}\n        consume(original)"));
    let write = |statement, owned| FlagWrite {
        statement,
        owner: 0,
        owned,
    };
    for (source, origin, moved_first) in [(before, NEXT, true), (tail, INITIAL, false)] {
        let input = project(&source, "observe").unwrap();
        let plan = flow_flags(&input).unwrap();
        let old = &plan.overwrites[&(2, 0)];
        assert!(!old.always_owned);
        assert_eq!(old.origins, [origin].into());
        assert_eq!(plan.returns[&3], std::slice::from_ref(old));
        assert_eq!(plan.flags, [0].into());
        let init = vec![write(0, true)];
        let consume = vec![write(0, true), write(1, false)];
        assert_eq!(
            plan.writes,
            if moved_first {
                [(0, consume), (2, init)].into()
            } else {
                [(0, init), (2, consume)].into()
            }
        );

        let own = Own { argument: 0 };
        if moved_first {
            check_paths(
                &input,
                NEXT,
                [&[own], &[own, Return], &[own, Overwrite, Return]],
            );
        } else {
            check_paths(
                &input,
                NEXT,
                [&[Return], &[Overwrite, own], &[Overwrite, own, own]],
            );
        }
    }
}

#[test]
fn a_possible_second_move_rejects_the_graph_even_on_the_zero_round_path() {
    let source = SOURCE.replace(REPLACE, "consume(original)");
    let input = project(&source, "observe").unwrap();
    let start = source.rfind("original").unwrap();
    let span = Span {
        start,
        end: start + "original".len(),
    };
    let error = Failure::Reject {
        code: "MOVE_UNAVAILABLE",
        local: 0,
        span,
        conflict: None,
    };
    assert_eq!(flow_flags(&input).unwrap_err(), error);
    assert_eq!(trace::replay(&input, &path(0)).unwrap_err(), error);
    // 上一轮的合法移交与本轮失败共用同一源码位置。
    assert_eq!(unique_prior_move(&input).unwrap(), Some(span));
}

#[test]
fn only_the_checked_counter_and_straight_root_effects_may_be_projected() {
    let renamed = SOURCE
        .replace("round", "index")
        .replace("while", "/* 计数 */ while");
    let input = project(&renamed, "observe").unwrap();
    let condition = input.blocks[1].span;
    assert_eq!(&renamed[condition.start..condition.end], "index < limit");
    for (from, to) in [
        ("Int = 0", "Int = 1"),
        ("round < limit", "round <= limit"),
        ("round < limit", "round < round"),
        ("round + 1", "limit + 1"),
        ("round + 1", "round + 2"),
        ("round = round + 1", "println(\"tick\")"),
        (REPLACE, "var local = Resource(\"inner\")"),
        (REPLACE, "round = 0"),
        (REPLACE, "break"),
        (REPLACE, "original = fresh()"),
    ] {
        let source =
            SOURCE.replace(from, to) + "fun fresh(): Resource { return Resource(\"other\") }\n";
        host::with_source(&source, |_, _, _| Ok(())).unwrap();
        assert!(project(&source, "observe").is_err(), "{to}");
    }
    assert!(super::cleanup_input::from_source(SOURCE, "observe").is_err());
}

const HANDOFF: &str = "val fresh = Resource(\"next\")\n        val moved = fresh";
// 显式槽先开启寿命，随后才执行构造。
const FRESH: ResourceId = ResourceId {
    block: 2,
    init_index: 1,
};

#[test]
fn each_iteration_closes_only_its_remaining_instances_in_reverse_order() {
    let source = SOURCE.replace(
        REPLACE,
        &format!("{HANDOFF}\n        val last = Resource(\"last\")"),
    );
    let input = project(&source, "observe").unwrap();
    let plan = flow_flags(&input).unwrap();
    // 三个槽都结束寿命。fresh 已移空，moved 持有 fresh 的实例。
    assert_eq!(plan.storage_ends.len(), 2);
    let last = ResourceId {
        block: 2,
        init_index: 5,
    };
    for (statement, owner, site) in [(6, 3, last), (7, 2, FRESH)] {
        let drop = &plan.storage_ends[&(2, statement)];
        assert_eq!(drop.owner, owner);
        assert!(drop.always_owned);
        assert_eq!(drop.origins, [site].into());
    }
    let replay = trace::Replay::new(&input).unwrap();
    for rounds in 0..=2 {
        let events = replay.replay(&path(rounds)).unwrap();
        let mut events = events.iter();
        for round in 1..=rounds {
            for (owner, site) in [(3, last), (2, FRESH)] {
                let event = events.next().unwrap();
                assert_eq!((event.disposition, event.owner), (StorageDead, owner));
                assert_eq!(
                    (event.instance.site, event.instance.occurrence),
                    (site, round)
                );
            }
        }
        let root = events.next().unwrap();
        assert_eq!((root.disposition, root.instance.site), (Return, INITIAL));
        assert!(events.next().is_none());
    }
}

#[test]
fn moving_into_a_root_keeps_the_instance_alive_across_the_backedge() {
    let source = SOURCE.replace(REPLACE, &format!("{HANDOFF}\n        original = moved"));
    let input = project(&source, "observe").unwrap();
    let plan = flow_flags(&input).unwrap();
    assert!(plan.storage_ends.is_empty());
    assert_eq!(plan.returns[&3][0].origins, [INITIAL, FRESH].into());
    assert_eq!(plan.overwrites[&(2, 4)], plan.returns[&3][0]);
    check_paths(
        &input,
        FRESH,
        [
            &[Return],
            &[Overwrite, Return],
            &[Overwrite, Overwrite, Return],
        ],
    );
}

#[test]
fn a_second_read_in_the_iteration_points_back_to_the_initializer_operand() {
    let source = SOURCE.replace(REPLACE, &format!("{HANDOFF}\n        consume(fresh)"));
    let input = project(&source, "observe").unwrap();
    let read = source.rfind("fresh").unwrap();
    let prior = source.find("= fresh").unwrap() + 2;
    assert_eq!(
        flow_flags(&input).unwrap_err(),
        Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: 1,
            span: Span {
                start: read,
                end: read + 5
            },
            conflict: None,
        }
    );
    assert_eq!(
        unique_prior_move(&input).unwrap(),
        Some(Span {
            start: prior,
            end: prior + 5
        })
    );
}
