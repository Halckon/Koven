//! 只核解构后的调用与退出。构造、deinit 和 main 的输出不在这段轨迹中。
use super::{dual_source, from_source, graph, ownership, spot};
use crate::field_input::structural::join::sink::{Event, exits};

const LEFT: Option<&str> = Some("own left: Resource");
const RIGHT: Option<&str> = Some("own right: Resource");
const ITEM: Option<&str> = Some("own item: Resource");

fn drop_at(text: &str, origin: &str, parameter: Option<&str>) -> Event {
    Event::Drop {
        origin: spot(text, " = ", origin),
        parameter: parameter.map(|decl| spot(text, "", decl)),
    }
}

fn print(text: &str, literal: &str) -> Event {
    Event::Print(spot(text, "println(", literal))
}

#[test]
fn each_call_runs_once_before_reverse_parameter_drops_and_any_caller_drops() {
    for pattern in ["first, second", "second, first"] {
        let text = dual_source(
            pattern,
            "if (flag) { both(right = first, left = second) } else { both(first, second) }",
        );
        let both = |right, left| {
            vec![
                print(&text, "\"both\""),
                drop_at(&text, right, RIGHT),
                drop_at(&text, left, LEFT),
            ]
        };
        assert_eq!(
            exits(&text, "probe").unwrap(),
            [
                (vec![0, 1, 3], both("a()", "b()")),
                (vec![0, 2, 3], both("b()", "a()"))
            ]
            .into()
        );

        let text = dual_source(
            pattern,
            "if (flag) { take(first)\n        return } else {}\n    both(right = second, left = first)",
        );
        let early = vec![
            print(&text, "\"take\""),
            drop_at(&text, "a()", ITEM),
            drop_at(&text, "b()", None),
        ];
        let suffix = vec![
            print(&text, "\"both\""),
            drop_at(&text, "b()", RIGHT),
            drop_at(&text, "a()", LEFT),
        ];
        assert_eq!(
            exits(&text, "probe").unwrap(),
            [(vec![0, 1], early), (vec![0, 2, 3], suffix)].into()
        );
    }
}

#[test]
fn the_empty_arm_drops_in_reverse_binding_order() {
    // 单臂双交付只核离线义务，没有原生输出可供对照。
    for (pattern, order) in [
        ("first, second", ["b()", "a()"]),
        ("second, first", ["a()", "b()"]),
    ] {
        for (body, arm) in [
            (
                "if (flag) { both(right = first, left = second) } else {}",
                1,
            ),
            (
                "if (flag) {} else { both(right = first, left = second) }",
                2,
            ),
        ] {
            let text = dual_source(pattern, body);
            let call = vec![
                print(&text, "\"both\""),
                drop_at(&text, "a()", RIGHT),
                drop_at(&text, "b()", LEFT),
            ];
            let returned = order.map(|origin| drop_at(&text, origin, None)).into();
            assert_eq!(
                exits(&text, "probe").unwrap(),
                [(vec![0, arm, 3], call), (vec![0, 3 - arm, 3], returned)].into()
            );
        }
    }
}

#[test]
fn only_the_selected_overload_runs_and_each_invocation_finishes_before_the_next() {
    let text = dual_source(
        "first, second",
        "if (flag) { take(first) } else {}\n    take(second)",
    )
    .replace(
        "fun take(",
        "fun take(own n: Int): Unit { if (true) {} }\nfun take(",
    )
    .replace("println(\"take\")", "println(\"甲\")\n    println(\"乙\")");
    let call = |origin| {
        vec![
            print(&text, "\"甲\""),
            print(&text, "\"乙\""),
            drop_at(&text, origin, ITEM),
        ]
    };
    let mut yes = call("a()");
    yes.extend(call("b()"));
    let mut no = call("b()");
    no.push(drop_at(&text, "a()", None));
    assert_eq!(
        exits(&text, "probe").unwrap(),
        [(vec![0, 1, 3], yes), (vec![0, 2, 3], no)].into()
    );

    let text = text.replace(": Unit { println(\"甲\")\n    println(\"乙\") }", " {}");
    assert_eq!(
        exits(&text, "probe").unwrap()[&[0, 1, 3][..]],
        [drop_at(&text, "a()", ITEM), drop_at(&text, "b()", ITEM)]
    );
}

#[test]
fn an_unsupported_selected_body_rejects_all_exits_but_preserves_the_handoff_projection() {
    let text = dual_source(
        "first, second",
        "if (flag) { take(first) } else { both(first, second) }",
    );
    for invalid in [
        text.replace("println(\"both\")", "println(\"both\")\n    take(left)"),
        text.replace("println(\"both\")", "if (true) { println(\"both\") }"),
        text.replace("println(\"both\")", "println(left.name)"),
        text.replace("println(\"both\")", "println(\"value=${true}\")"),
        text.replace("println(\"both\")", "return"),
        text.replace(
            "fun both(own left: Resource, own right: Resource)",
            "fun <T> both(own left: T, own right: T)",
        ),
        format!("fun println(borrow text: String): Unit {{}}\n{text}"),
    ] {
        let projection = from_source(&invalid, "probe").unwrap();
        ownership::analyze(graph::validate(projection.graph).unwrap()).unwrap();
        assert!(exits(&invalid, "probe").is_err(), "{invalid}");
    }
}

#[test]
fn one_invalid_move_prevents_even_the_valid_arm_from_being_reported() {
    let text = dual_source(
        "first, second",
        "if (flag) { take(first) } else { both(first, first) }",
    );
    let projection = from_source(&text, "probe").unwrap();
    assert!(ownership::analyze(graph::validate(projection.graph).unwrap()).is_err());
    assert!(exits(&text, "probe").is_err());
}
