//! 只投影工厂正常返回后的义务。make 和 take 的打印供同源码原生对照。
use super::{Outcome, check, field_input, from_source, site, spot};

fn source(pattern: &str, calls: &str) -> String {
    format!(
        r#"class Resource(val name: String) {{ deinit() {{ println(this.name) }} }}
value class Pair(val first: Resource, val second: Resource)
fun make(): Pair {{
    println("make")
    return Pair(Resource("A".clone()), Resource("B".clone()))
}}
fun take(own item: Resource): Unit {{ println("take") }}
fun probe(): Unit {{
    val ({pattern}) = make()
{calls}}}
fun main() {{
    probe()
    println("done")
}}
"#
    )
}

#[test]
fn the_returned_fields_keep_their_identity_without_a_named_root() {
    for (pattern, remaining) in [("first, second", vec![1, 0]), ("second, first", vec![0, 1])] {
        for deliver in [false, true] {
            let text = source(pattern, if deliver { "    take(first)\n" } else { "" });
            let input = from_source(&text, "probe").unwrap();
            assert_eq!(input.initializer, spot(&text, " = ", "make()"));
            assert_eq!(input.prior_handoff, None);
            let (handoffs, drops) = if deliver {
                (vec![(0, spot(&text, "take(", "first"))], vec![1])
            } else {
                (vec![], remaining.clone())
            };
            assert_eq!(check(&input), Ok(Outcome::Accepted { handoffs, drops }));
        }
    }
}

#[test]
fn a_second_delivery_points_to_the_binding_and_its_first_move() {
    let text = source("second, first", "    take(first)\n    take(first)\n");
    assert_eq!(
        check(&from_source(&text, "probe").unwrap()),
        Ok(Outcome::Rejected {
            primary: site(365, 370),
            origin: site(349, 354),
            parameter: Some(site(241, 259))
        })
    );
}

#[test]
fn the_selected_zero_argument_overload_supplies_the_split() {
    let text = source("second, first", "    take(first)\n").replace(
        "fun make()",
        "fun make(value: Int): Int { return value }\nfun make()",
    );
    assert_eq!(
        check(&from_source(&text, "probe").unwrap()),
        Ok(Outcome::Accepted {
            handoffs: vec![(0, spot(&text, "take(", "first"))],
            drops: vec![1]
        })
    );
}

#[test]
fn copy_bindings_can_be_passed_again() {
    let text = "value class Pair(val first: Int, val second: Int)
fun make(): Pair { return Pair(11, 22) }
fun take(own item: Int): Unit {}
fun probe(): Unit {
    val (second, first) = make()
    take(first)
    take(first)
}
";
    let input = from_source(text, "probe").unwrap();
    assert!(input.copy);
    assert_eq!(
        check(&input),
        Ok(Outcome::Accepted {
            handoffs: vec![],
            drops: vec![]
        })
    );
    assert!(field_input::from_source("fun probe(): Unit {}", "probe").is_err());
}

#[test]
fn only_the_single_direct_result_and_its_bindings_are_in_scope() {
    let text = source("second, first", "    take(first)\n");
    for invalid in [
        text.replace("fun make()", "fun make(n: Int)")
            .replace(" = make()", " = make(0)"),
        text.replace("fun make()", "fun <T> make()")
            .replace(" = make()", " = make<Int>()"),
        text.replace(" = make()", " = (make())"),
        text.replace("take(first)", "take(make().first)"),
        text.replace("    val (", "    take(make().first)\n    val ("),
        text.replace("fun probe()", "fun probe(own pair: Pair)")
            .replace("    probe()", "    probe(make())"),
    ] {
        crate::host::with_source(&invalid, |_, _, _| Ok(())).unwrap();
        assert!(from_source(&invalid, "probe").is_err(), "{invalid}");
    }
}

fn both(arguments: &str) -> String {
    source("second, first", &format!("    both({arguments})\n")).replace(
        "take(own item: Resource): Unit { println(\"take\") }",
        "both(own left: Resource, own right: Resource): Unit { println(\"both\") }",
    )
}

#[test]
fn argument_order_controls_handoffs_even_when_labels_select_the_same_parameters() {
    for (args, uses) in [
        (
            "first, second",
            [(0, "both(", "first"), (1, "first, ", "second")],
        ),
        (
            "right = second, left = first",
            [(1, "right = ", "second"), (0, "left = ", "first")],
        ),
        (
            "right = first, left = second",
            [(0, "right = ", "first"), (1, "left = ", "second")],
        ),
    ] {
        let text = both(args);
        let input = from_source(&text, "probe").unwrap();
        let handoffs = uses
            .into_iter()
            .map(|(id, prefix, token)| (id, spot(&text, prefix, token)))
            .collect();
        assert_eq!(
            check(&input),
            Ok(Outcome::Accepted {
                handoffs,
                drops: vec![]
            })
        );
    }
}

#[test]
fn a_repeated_argument_points_to_the_second_selected_parameter() {
    for (args, primary, origin, parameter) in [
        (
            "right = first, left = first",
            site(392, 397),
            site(378, 383),
            site(241, 259),
        ),
        (
            "second, second",
            site(378, 384),
            site(370, 376),
            site(261, 280),
        ),
    ] {
        let text = both(args);
        assert_eq!(
            check(&from_source(&text, "probe").unwrap()),
            Ok(Outcome::Rejected {
                primary,
                origin,
                parameter: Some(parameter)
            })
        );
    }
}

#[test]
fn every_argument_must_project_even_after_a_move_error() {
    for invalid in [
        both("first, second").replace("own right", "borrow right"),
        both("first, (second)"),
        both("first, first").replace(
            "both(first, first)",
            "both(first, first)\n    both(first, make().second)",
        ),
    ] {
        crate::host::with_source(&invalid, |_, _, _| Ok(())).unwrap();
        assert!(from_source(&invalid, "probe").is_err(), "{invalid}");
    }
}
