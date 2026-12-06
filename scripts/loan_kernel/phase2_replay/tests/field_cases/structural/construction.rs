//! 对照具名构造实参、字段声明和绑定的三种顺序。
use super::{Outcome, TypeClass, check, from_source, site, spot};
use crate::field_input::structural::with_origins;

pub(super) fn source(pattern: &str, args: &str, calls: &str) -> String {
    format!(
        r#"class Resource(val name: String) {{ deinit() {{ println(this.name) }} }}
value class Pair(val first: Resource, val second: Resource)
fun a(): Resource {{
    println("a")
    return Resource("A".clone())
}}
fun b(): Resource {{
    println("b")
    return Resource("B".clone())
}}
fun take(own item: Resource): Unit {{ println("take") }}
fun probe(): Unit {{
    val ({pattern}) = Pair({args})
{calls}}}
fun main() {{
    probe()
    println("done")
}}
"#
    )
}

const REVERSED: &str = "second = b(), first = a()";

#[test]
fn binding_order_controls_the_remaining_drops() {
    for (pattern, drops) in [("first, second", vec![1, 0]), ("second, first", vec![0, 1])] {
        let text = source(pattern, REVERSED, "");
        let input = from_source(&text, "probe").unwrap();
        assert_eq!(
            input.initializer,
            spot(&text, " = ", &format!("Pair({REVERSED})"))
        );
        assert_eq!(
            check(&input),
            Ok(Outcome::Accepted {
                handoffs: vec![],
                drops
            })
        );
    }
}

#[test]
fn changing_labels_changes_the_origin_of_the_delivered_field() {
    for (args, first, second) in [
        (REVERSED, "a()", "b()"),
        ("first = b(), second = a()", "b()", "a()"),
        ("a(), b()", "a()", "b()"),
    ] {
        let text = source("second, first", args, "    take(first)\n");
        let (input, origins) = with_origins(&text, "probe").unwrap();
        let operand = |name: &str| {
            let start = input.initializer.start
                + text[input.initializer.start..input.initializer.end]
                    .find(name)
                    .unwrap();
            site(start, start + name.len())
        };
        assert_eq!(origins, [operand(first), operand(second)]);
        assert_eq!(
            check(&input),
            Ok(Outcome::Accepted {
                handoffs: vec![(0, spot(&text, "take(", "first"))],
                drops: vec![1]
            })
        );
    }
}

#[test]
fn moving_a_binding_twice_still_points_to_the_first_handoff() {
    let text = source(
        "second, first",
        REVERSED,
        "    take(first)\n    take(first)\n",
    );
    assert_eq!(
        check(&from_source(&text, "probe").unwrap()),
        Ok(Outcome::Rejected {
            primary: site(431, 436),
            origin: site(415, 420),
            parameter: Some(site(282, 300))
        })
    );
}

#[test]
fn instantiated_fields_distinguish_copy_and_resource_arguments() {
    for (declaration, constructor) in [
        ("Pair<A, B>(val first: A, val second: B)", "Pair"),
        (
            "Pair<A, B>(val first: A, val second: B)",
            "Pair<Resource, Int>",
        ),
        ("Pair(val first: Resource, val second: Int)", "Pair"),
    ] {
        let text = format!(
            r#"class Resource(val id: Int) {{ deinit() {{ println("${{this.id}}") }} }}
value class {declaration}
fun read(own n: Int): Unit {{ println("${{n}}") }}
fun probe(): Unit {{
    val (second, first) = {constructor}(second = 22, first = Resource(11))
    read(second)
    read(second)
}}
fun main() {{ probe() }}
"#
        );
        let (input, origins) = with_origins(&text, "probe").unwrap();
        assert_eq!(
            origins,
            [
                spot(&text, "first = ", "Resource(11)"),
                spot(&text, "second = ", "22")
            ]
        );
        assert_eq!(input.fields[0].1, TypeClass::LexicalResource);
        assert_eq!(input.fields[1].1, TypeClass::Copyable);
        assert_eq!(
            check(&input),
            Ok(Outcome::Accepted {
                handoffs: vec![],
                drops: vec![0]
            })
        );
    }
}

#[test]
fn copying_an_entire_construction_leaves_both_bindings_reusable() {
    let text = r#"value class Pair<A, B>(val first: A, val second: B)
fun read(own n: Int): Unit { println("${n}") }
fun probe(): Unit {
    val (second, first) = Pair(second = 22, first = 11)
    read(first)
    read(second)
    read(first)
    read(second)
}
fun main() { probe() }
"#;
    let input = from_source(text, "probe").unwrap();
    assert!(input.copy);
    assert_eq!(
        check(&input),
        Ok(Outcome::Accepted {
            handoffs: vec![],
            drops: vec![]
        })
    );
}

#[test]
fn an_unchecked_move_cannot_hide_inside_a_constructor_operand() {
    let text = "class R(val id: Int) {}
value class Pair(val first: R, val second: R)
fun wrap(own r: R): R { return r }
fun id(): Int { return 1 }
fun probe(): Unit {
    val (first, second) = Pair(R(1), R(2))
}
";
    for invalid in [
        text.replace("R(2)", "wrap(R(2))"),
        text.replace("R(2)", "R(id())"),
        text.replace("R(2)", "(R(2))"),
        text.replace("fun probe()", "fun probe(own r: R)")
            .replace("R(1), R(2)", "r, r"),
    ] {
        crate::host::with_source(&invalid, |_, _, _| Ok(())).unwrap();
        assert!(from_source(&invalid, "probe").is_err(), "{invalid}");
    }
}
