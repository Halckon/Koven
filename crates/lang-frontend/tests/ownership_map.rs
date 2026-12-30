//! SPEC-0288: Map 参数交付与 receiver 权限的 MemoryDocument/Rooted 合同。
use lang_frontend::{
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::Expression,
    type_checking::UnitExpressionId,
};

#[path = "ownership_map/consume.rs"]
mod consume;
#[path = "ownership_map/temporary_queries.rs"]
mod temporary_queries;
#[path = "ownership_map/unit_contract.rs"]
mod unit_contract;
use unit_contract::{check_each, expression};

#[test]
fn map_queries_borrow_string_keys_and_allow_reuse() {
    check_each(
        "fun run(m: Map<String, Int>, key: String): Unit {\n m.contains(key)\n m.get(key)\n val v = m[key]\n println(key)\n}",
        |_, _, _, unit| {
            assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        },
    );
}

#[test]
fn map_subscript_releases_a_temporary_string_key_after_query() {
    check_each(
        "fun run(m: Map<String, Int>): Unit {\n val result = m[\"key\"]\n}",
        |_, _, _, unit| {
            assert!(unit.drops().iter().any(|drop| matches!(
                drop.point(),
                UnitDropPoint::CallReturn(_)
            ) && matches!(
                drop.target(),
                UnitDropTarget::Temporary(_)
            )));
        },
    );
}

#[test]
fn map_mutation_requires_mutable_receiver() {
    for operation in ["m.put(1, 2)", "m.remove(1)", "m[1] = 2"] {
        check_each(
            &format!("fun run(): Unit {{\n val m = mutableMapOf<Int, Int>()\n {operation}\n}}"),
            |_, _, _, unit| {
                assert!(
                    unit.diagnostics()
                        .iter()
                        .any(|d| d.code().to_string() == "L0134"),
                    "{operation}: {:?}",
                    unit.diagnostics()
                );
            },
        );
    }
}

#[test]
fn map_put_owns_string_key_and_move_only_value() {
    for operation in ["m.put(key, value)", "m[key] = value"] {
        check_each(
            &format!(
                "class Resource {{}}\nfun run(key: String, value: Resource): Unit {{\n var m = mutableMapOf<String, Resource>()\n {operation}\n}}"
            ),
            |_, _, _, unit| {
                assert!(
                    unit.diagnostics()
                        .iter()
                        .any(|d| d.code().to_string() == "L0133"),
                    "{operation}: {:?}",
                    unit.diagnostics()
                );
            },
        );
    }
}

#[test]
fn map_remove_borrows_string_key() {
    check_each(
        "fun run(key: String): Unit {\n var m = mutableMapOf<String, Int>()\n m.remove(key)\n println(key)\n}",
        |_, _, _, unit| {
            assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        },
    );
}

#[test]
fn map_size_borrows_the_computed_integer_not_a_map_place() {
    use lang_frontend::ownership_checking::{LoanKind, UnitLoanTarget};
    for (container, size) in [("Map", "m.size"), ("MutableMap", "(m.size)")] {
        let call_text = format!("observe({size})");
        let text = format!(
            "fun observe(size: Int): Unit {{}}\nfun run(m: {container}<String, Int>): Unit {{ {call_text} }}"
        );
        check_each(&text, |sources, file, source_unit, owned| {
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            let call = expression(sources, file, &call_text, |node| {
                matches!(node, Expression::Call { .. })
            });
            let size = expression(sources, file, size, |node| {
                matches!(node, Expression::Member { .. } | Expression::Group { .. })
            });
            let call = UnitExpressionId::new(source_unit, call);
            let size = UnitExpressionId::new(source_unit, size);
            let loans = owned.loans_ending_at(call).collect::<Vec<_>>();
            let [loan] = loans.as_slice() else {
                panic!("one synchronous borrow of the computed integer");
            };
            assert_eq!(loan.argument(), size);
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(loan.target(), &UnitLoanTarget::Temporary(size));
            assert!(owned.clone().validate().is_ok());
        });
    }
}

#[test]
fn map_temporary_null_comparisons_publish_one_result_cleanup() {
    for (ty, value) in [
        ("String", "\"text\".clone()"),
        ("Text", "Text(\"text\".clone())"),
        ("Resource", "Resource()"),
    ] {
        for condition in [
            "m.remove(1) != null",
            "null == m.remove(1)",
            "((m.remove(1))) == null",
            "null != ((m.remove(1)))",
        ] {
            let source = format!(
                "value class Text(val text: String)\nclass Resource {{ deinit() {{ println(\"drop\") }} }}\nfun run(): Unit {{ var m = mutableMapOf<Int, {ty}>(); m.put(1, {value}); val present = {condition}; if (present) {{ println(\"yes\") }} }}"
            );
            check_each(&source, |sources, file, source_unit, unit| {
                assert!(
                    unit.diagnostics().is_empty(),
                    "{source}: {:?}",
                    unit.diagnostics()
                );
                let call = expression(sources, file, "m.remove(1)", |node| {
                    matches!(node, Expression::Call { .. })
                });
                let binary = expression(sources, file, condition, |node| {
                    matches!(node, Expression::Binary { .. })
                });
                let drops = unit
                    .drops()
                    .iter()
                    .filter(|fact| matches!(fact.point(), UnitDropPoint::AfterBinaryOperands(_)))
                    .collect::<Vec<_>>();
                let [drop] = drops.as_slice() else {
                    panic!("exactly the actual result, never the null literal: {source}")
                };
                assert_eq!(
                    drop.target(),
                    UnitDropTarget::Temporary(UnitExpressionId::new(source_unit, call))
                );
                assert_eq!(
                    drop.point(),
                    UnitDropPoint::AfterBinaryOperands(UnitExpressionId::new(source_unit, binary))
                );
                assert_eq!(
                    drop.value_origin(),
                    file.ast().expressions().get(call).unwrap().span()
                );
            });
        }
    }
}

#[test]
fn map_temporary_null_cleanup_excludes_copyable_named_borrowed_and_incomplete_results() {
    for source in [
        "fun run() { var m = mutableMapOf<Int, Int>(); val present = m.remove(1) != null }",
        "fun run() { var m = mutableMapOf<Int, String>(); val value = m.remove(1); val present = value != null }",
        "class Resource {}\nfun view(source: Resource?): borrow Resource? from source = source\nfun run(source: Resource?) { borrow val value = view(source); val present = value != null }",
        "fun run() { var m = mutableMapOf<Int, String>(); val present = m.remove(error(\"stop\")) != null }",
    ] {
        check_each(source, |_, _, _, unit| {
            assert!(
                unit.diagnostics().is_empty(),
                "{source}: {:?}",
                unit.diagnostics()
            );

            assert!(
                !unit
                    .drops()
                    .iter()
                    .any(|fact| matches!(fact.point(), UnitDropPoint::AfterBinaryOperands(_))),
                "{source}"
            );
        });
    }
}

#[test]
fn map_temporary_null_direct_borrow_result_is_read_without_an_owner() {
    let source = "class Resource {}\nfun view(source: Resource?): borrow Resource? from source = source\nfun run(source: Resource?) { val present = view(source) != null }";
    check_each(source, |_, _, _, unit| {
        // SPEC-1521：借用结果可直接判空，但不产生 owned 临时值，因此没有析构。
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());

        assert!(unit.drops().is_empty());
    });
}

#[test]
fn map_temporary_null_cleanup_keeps_key_call_return_separate() {
    let source = "fun run() { var m = mutableMapOf<String, String>(); val present = m.remove(\"key\".clone()) != null }";
    check_each(source, |sources, file, source_unit, unit| {
        let result = expression(sources, file, "m.remove(\"key\".clone())", |node| {
            matches!(node, Expression::Call { .. })
        });
        let key = expression(sources, file, "\"key\".clone()", |node| {
            matches!(node, Expression::Call { .. })
        });
        let binary = expression(sources, file, "m.remove(\"key\".clone()) != null", |node| {
            matches!(node, Expression::Binary { .. })
        });
        let results = unit
            .drops()
            .iter()
            .filter(|fact| matches!(fact.point(), UnitDropPoint::AfterBinaryOperands(_)))
            .collect::<Vec<_>>();
        let [drop] = results.as_slice() else {
            panic!("one result cleanup")
        };
        assert_eq!(
            drop.target(),
            UnitDropTarget::Temporary(UnitExpressionId::new(source_unit, result))
        );
        assert_eq!(
            drop.point(),
            UnitDropPoint::AfterBinaryOperands(UnitExpressionId::new(source_unit, binary))
        );
        assert_eq!(
            drop.value_origin(),
            file.ast().expressions().get(result).unwrap().span()
        );
        let key_span = file.ast().expressions().get(key).unwrap().span();
        let keys = unit
            .drops()
            .iter()
            .filter(|fact| {
                matches!(fact.target(), UnitDropTarget::Temporary(_))
                    && fact.value_origin() == key_span
            })
            .collect::<Vec<_>>();
        let [drop] = keys.as_slice() else {
            panic!("one key cleanup")
        };
        assert_eq!(
            drop.target(),
            UnitDropTarget::Temporary(UnitExpressionId::new(source_unit, key))
        );
        assert_eq!(
            drop.point(),
            UnitDropPoint::CallReturn(UnitExpressionId::new(source_unit, result))
        );
    });
}

#[test]
fn map_temporary_null_comparison_keeps_inout_receiver_place_rejection() {
    check_each(
        "fun run() { val present = mutableMapOf<Int, String>().remove(1) != null }",
        |_, _, _, unit| {
            assert!(
                unit.diagnostics()
                    .iter()
                    .any(|d| d.code().to_string() == "L0134")
            );

            assert!(unit.drops().is_empty());
        },
    );
}

#[test]
fn map_subscript_borrows_an_indexed_string_key_until_query_completion() {
    use lang_frontend::ownership_checking::{LoanKind, UnitLoanTarget};
    check_each(
        "fun run(m: Map<String, Int>, own keys: List<String>): Int = m[keys[0]] ?: -1",
        |sources, _, _, unit| {
            assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
            assert!(unit.deferred().is_empty(), "{:?}", unit.deferred());
            let [loan] = unit.loans() else {
                panic!("{:?}", unit.loans())
            };
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(sources.slice(loan.begin_span()).unwrap(), "keys[0]");
            let UnitLoanTarget::Place(place) = loan.target() else {
                panic!("{loan:?}")
            };
            assert!(place.element().is_some());
            assert!(
                unit.drops()
                    .iter()
                    .any(|drop| drop.target() == UnitDropTarget::Named(place.root())
                        && drop.point() == UnitDropPoint::CallReturn(loan.call()))
            );
        },
    );
}

#[test]
fn map_subscript_assignment_still_owns_the_key() {
    check_each(
        "fun run(inout m: MutableMap<String, Int>, keys: List<String>) { m[keys[0]] = 1 }",
        |_, _, _, unit| {
            let [error] = unit.diagnostics() else {
                panic!("{:?}", unit.diagnostics())
            };
            assert_eq!(error.code().to_string(), "L0136");
            assert!(unit.loans().is_empty());
        },
    );
}

#[test]
fn map_subscript_keeps_temporary_key_storage_alive_through_the_query() {
    use lang_frontend::ownership_checking::{LoanKind, UnitLoanTarget};
    check_each(
        "fun run(m: Map<String, Int>): Int = m[(listOf(\"key\")[0])] ?: -1",
        |sources, file, source, unit| {
            assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
            assert!(unit.deferred().is_empty(), "{:?}", unit.deferred());
            let owner = UnitExpressionId::new(
                source,
                expression(sources, file, "listOf(\"key\")", |node| {
                    matches!(node, Expression::Call { .. })
                }),
            );
            let loan = unit
                .loans()
                .iter()
                .find(|loan| loan.target() == &UnitLoanTarget::Temporary(owner))
                .unwrap();
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(
                sources.slice(loan.begin_span()).unwrap(),
                "(listOf(\"key\")[0])"
            );
            let drops = unit
                .drops()
                .iter()
                .filter(|drop| drop.target() == UnitDropTarget::Temporary(owner))
                .collect::<Vec<_>>();
            assert_eq!(drops.len(), 1);
            assert_eq!(drops[0].point(), UnitDropPoint::CallReturn(loan.call()));
        },
    );
}

const MAP_LOOKUP_PREFIX: &str = r#"class Store(var items: MutableMap<String, Int>, var other: MutableMap<String, Int>)
fun edit(inout m: MutableMap<String, Int>): Int { m["x"] = 2; return 0 }
fun editKey(inout m: MutableMap<String, Int>): String { m["x"] = 2; return "x" }
fun take(own m: MutableMap<String, Int>): Int = 0
fun run(own input: MutableMap<String, Int>, own store: Store, keys: List<String>) {
    var m = input
    var s = store
"#;

#[test]
fn subscript_borrows_the_map_before_evaluating_the_key_like_get() {
    for query in [
        "m.get(keys[edit(&m)])",
        "m[keys[edit(&m)]]",
        "m[keys[take(m)]]",
        "s.items[keys[edit(&s.items)]]",
        "(s.items)[keys[edit(&s.items)]]",
        "m[editKey(&m)]",
    ] {
        let text = format!("{MAP_LOOKUP_PREFIX}    val n = {query} ?: -1\n}}");
        check_each(&text, |_, _, _, unit| {
            let [error] = unit.diagnostics() else {
                panic!("{query}: {:?}", unit.diagnostics())
            };
            assert_eq!(error.code().to_string(), "L0135", "{query}");
            assert!(unit.drops().is_empty(), "{query}");
        });
    }
}

#[test]
fn subscript_allows_shared_nested_access_disjoint_mutation_and_later_writes() {
    let text = format!(
        "{MAP_LOOKUP_PREFIX}
    val first = s.items[keys[edit(&s.other)]]
    val second = m[keys[m[\"index\"] ?: 0]]
    s.items[\"x\"] = 3
    m[\"x\"] = 4
}}"
    );
    check_each(&text, |_, _, _, unit| {
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert!(unit.deferred().is_empty(), "{:?}", unit.deferred());
    });
}
