use super::{cleanup_input::counted_from_source as project, host};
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
fn check_paths(input: &Input, expected: [&[Disposition]; 3]) {
    let replay = trace::Replay::new(input).unwrap();
    for (rounds, dispositions) in expected.into_iter().enumerate() {
        let events = replay.replay(&path(rounds)).unwrap();
        assert_eq!(events.len(), dispositions.len());
        for (i, (event, disposition)) in events.iter().zip(dispositions).enumerate() {
            assert_eq!(event.owner, 0);
            assert_eq!(event.disposition, *disposition);
            assert_eq!(event.instance.site, if i == 0 { INITIAL } else { NEXT });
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
            check_paths(&input, [&[own], &[own, Return], &[own, Overwrite, Return]]);
        } else {
            check_paths(
                &input,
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
        (REPLACE, "val local = Resource(\"inner\")"),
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
