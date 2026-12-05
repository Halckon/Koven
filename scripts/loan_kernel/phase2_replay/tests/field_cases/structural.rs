//! 使用与两版 kovenc 对照相同的源码，区分字段声明序、绑定序和调用序。
use super::{site, spot};
use crate::field_input::{self, structural::from_source};
use koven_offline_kernel::{
    destructure::{Outcome, check},
    input::TypeClass,
};

const PAIR: &str = "class Resource {}\nvalue class Pair<A, B>(val first: A, val second: B)\n";
const TAKE: &str = "fun take(own item: Resource): Unit {}\n";

fn probe(decls: &str, ty: &str, pattern: &str, suffix: &str) -> String {
    format!(
        "{PAIR}{decls}fun probe(own pair: Pair<{ty}>): Unit {{\n    val ({pattern}) = pair\n{suffix}}}\n"
    )
}

#[test]
fn binding_order_does_not_change_instantiated_field_identity() {
    for (pattern, order) in [("first, second", [0, 1]), ("second, first", [1, 0])] {
        let text = probe(
            &format!("{TAKE}fun takeInt(own item: Int): Unit {{}}\n"),
            "Resource, Int",
            pattern,
            "    take(first)\n    takeInt(second)\n",
        );
        assert!(field_input::from_source(&text, "probe").is_err());
        // 去掉显式 own 后仍能通过类型检查，但该调用不再是按值交付。
        let borrowed = text.replace("takeInt(own item", "takeInt(item");
        crate::host::with_source(&borrowed, |_, _, _| Ok(())).unwrap();
        assert!(from_source(&borrowed, "probe").is_err());
        let input = from_source(&text, "probe").unwrap();
        assert!(!input.copy);
        assert_eq!(input.bindings, order);
        assert_eq!(
            input.fields,
            [
                (spot(&text, "val ", "first"), TypeClass::PureMoveOnly),
                (spot(&text, "val ", "second"), TypeClass::Copyable)
            ]
        );
        assert_eq!(
            [input.uses[0].field, input.uses[1].field],
            [Some(0), Some(1)]
        );
        assert_eq!(
            check(&input),
            Ok(Outcome::Accepted {
                handoffs: vec![],
                drops: vec![]
            })
        );
    }
}

#[test]
fn a_copy_keeps_the_whole_source_but_a_consuming_split_moves_it_once() {
    let whole = |ty: &str| {
        probe(
            &format!("fun deliver(own item: Pair<{ty}>): Unit {{}}\n"),
            ty,
            "second, first",
            "    deliver(pair)\n",
        )
    };
    let copy = from_source(&whole("Int, Int"), "probe").unwrap();
    assert!(copy.copy);
    assert_eq!(
        check(&copy),
        Ok(Outcome::Accepted {
            handoffs: vec![],
            drops: vec![]
        })
    );
    let moved = from_source(&whole("Resource, Int"), "probe").unwrap();
    assert_eq!(
        check(&moved),
        Ok(Outcome::Rejected {
            primary: site(214, 218),
            origin: site(197, 201),
            parameter: site(82, 111)
        })
    );
    let twice = probe(
        TAKE,
        "Resource, Int",
        "second, first",
        "    take(first)\n    take(first)\n",
    );
    assert_eq!(
        check(&from_source(&twice, "probe").unwrap()),
        Ok(Outcome::Rejected {
            primary: site(213, 218),
            origin: site(197, 202),
            parameter: site(79, 97)
        })
    );
}

#[test]
fn identical_resource_types_keep_distinct_owners_when_bindings_are_reversed() {
    for (pattern, drops) in [("first, second", vec![1, 0]), ("second, first", vec![0, 1])] {
        for deliver in [false, true] {
            let (decl, call) = if deliver {
                (TAKE, "    take(first)\n")
            } else {
                ("", "")
            };
            for (declaration, ty) in [
                ("Pair(val first: Resource, val second: Resource)", "Pair"),
                (
                    "Pair<A, B>(val first: A, val second: B)",
                    "Pair<Resource, Resource>",
                ),
            ] {
                let text = format!(
                    concat!(
                        "class Resource(val name: String) {{ deinit() {{ println(this.name) }} }}\n",
                        "value class {}\n{}fun probe(own pair: {}): Unit {{\n",
                        "    val ({}) = pair\n{}}}\n",
                        "fun main() {{\n    probe(Pair(Resource(\"A\".clone()), Resource(\"B\".clone())))\n}}\n"
                    ),
                    declaration, decl, ty, pattern, call
                );
                let input = from_source(&text, "probe").unwrap();
                let expected = if deliver {
                    Outcome::Accepted {
                        handoffs: vec![(0, spot(&text, "take(", "first"))],
                        drops: vec![1],
                    }
                } else {
                    Outcome::Accepted {
                        handoffs: vec![],
                        drops: drops.clone(),
                    }
                };
                assert_eq!(check(&input), Ok(expected));
            }
        }
    }
}

#[test]
fn incomplete_patterns_and_unprojected_operands_never_produce_a_partial_result() {
    for (pattern, code) in [
        ("first", "L0118"),
        ("first, first", "L0079"),
        ("first, other", "L0080"),
    ] {
        let text = probe("", "Resource, Int", pattern, "");
        let error = from_source(&text, "probe")
            .err()
            .expect("invalid pattern must fail before projection");
        assert!(error.contains(code), "{error}");
    }
    let text = probe(
        TAKE,
        "Resource, Int",
        "first, second",
        "    take(first)\n    take(first)\n",
    );
    for invalid in [
        text.replace(" = pair", " = (pair)"),
        text.replace(
            "    take(first)\n}",
            "    take(first)\n    take(pair.first)\n}",
        ),
    ] {
        crate::host::with_source(&invalid, |_, _, _| Ok(())).unwrap();
        assert!(from_source(&invalid, "probe").is_err());
    }
}

#[test]
fn moving_one_ordinary_field_stays_on_the_partial_move_diagnostic_path() {
    use koven_offline_kernel::field_values;
    let text = format!(
        "{PAIR}{TAKE}fun deliver(own item: Pair<Resource, Int>): Unit {{}}\nfun probe(own pair: Pair<Resource, Int>): Unit {{\n    take(pair.first)\n    deliver(pair)\n}}\n"
    );
    assert!(from_source(&text, "probe").is_err());
    let input = field_input::from_source(&text, "probe").unwrap();
    assert_eq!(
        field_values::check(&input),
        Ok(field_values::Outcome::Rejected {
            code: "L0132",
            primary: site(223, 228),
            origin: site(45, 50),
            parameter: site(79, 97)
        })
    );
}
