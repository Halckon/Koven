//! SPEC-0245: named resource owners use lexical cleanup in both Unit input layouts.

use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        CompilationUnitOwnership, DropPoint, UnitDropPoint, UnitDropTarget,
        check_compilation_unit_ownership,
    },
    parser::{ParsedFile, parse_file},
    source::SourceMap,
    type_checking::{check_compilation_unit_types, standard_environments},
};

#[derive(Debug, PartialEq, Eq)]
struct NamedDrop {
    name: String,
    boundary: &'static str,
    text: String,
}

#[path = "ownership_resource_deinit/exchange.rs"]
mod exchange;
#[path = "ownership_resource_deinit/unit_plans.rs"]
mod unit_plans;
use unit_plans::plans;

fn point_text(
    sources: &SourceMap,
    parsed: &ParsedFile,
    point: DropPoint,
) -> (&'static str, String) {
    let (kind, span) = match point {
        DropPoint::AfterStatement(id) => (
            "statement",
            parsed.ast().statements().get(id).unwrap().span(),
        ),
        DropPoint::AfterExpression(id) => (
            "expression",
            parsed.ast().expressions().get(id).unwrap().span(),
        ),
        DropPoint::ControlTransfer(id) => (
            "transfer",
            parsed.ast().expressions().get(id).unwrap().span(),
        ),
        DropPoint::CallReturn(id) => ("call", parsed.ast().expressions().get(id).unwrap().span()),
        DropPoint::FunctionEntry(id) => ("entry", parsed.ast().items().get(id).unwrap().span()),
        DropPoint::BranchExit { control, .. } => (
            "branch",
            parsed.ast().expressions().get(control).unwrap().span(),
        ),
        DropPoint::LoopExit(id) => ("loop", parsed.ast().statements().get(id).unwrap().span()),
        other => panic!("unexpected drop boundary: {other:?}"),
    };
    (kind, sources.slice(span).unwrap().to_string())
}

const HEADER: &str = "class Guard { deinit() {} }\nclass Memory {}\nfun tick(): Unit {}\nfun inspect(value: Guard): Unit {}\n";

#[test]
fn unused_resources_wait_for_scope_and_reverse_declarations_while_memory_is_asap() {
    let body = "{ val first = Guard(); val memory = Memory(); val second = Guard(); tick() }";
    for drops in plans(&format!("{HEADER}fun run(): Unit {body}")) {
        assert_eq!(
            drops
                .iter()
                .map(|drop| drop.name.as_str())
                .collect::<Vec<_>>(),
            ["memory", "second", "first"]
        );
        assert!(drops[0].text.starts_with("val memory"), "{drops:?}");
        for drop in &drops[1..] {
            assert_eq!(drop.boundary, "statement");
            assert_eq!(drop.text, body);
        }
    }
}

#[test]
fn borrowing_a_resource_does_not_release_it_at_its_last_read() {
    let body = "{ val guard = Guard(); inspect(guard); tick() }";
    for drops in plans(&format!("{HEADER}fun run(): Unit {body}")) {
        assert_eq!(
            drops,
            [NamedDrop {
                name: "guard".into(),
                boundary: "statement",
                text: body.into()
            }]
        );
    }
}

#[test]
fn return_cleans_resources_inner_to_outer_in_reverse_order() {
    let text = format!(
        "{HEADER}fun run(flag: Boolean): Unit {{ val outer = Guard(); if (flag) {{ val first = Guard(); val second = Guard(); return }}; tick() }}"
    );
    for drops in plans(&text) {
        let returned = drops
            .iter()
            .filter(|drop| drop.boundary == "transfer")
            .map(|drop| drop.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(returned, ["second", "first", "outer"], "{drops:?}");
        let outer = drops
            .iter()
            .filter(|drop| drop.name == "outer")
            .collect::<Vec<_>>();
        assert_eq!(outer.len(), 2, "{drops:?}");
        assert_eq!(outer[1].boundary, "statement");
    }
}

#[test]
fn moving_a_resource_leaves_only_the_destination_cleanup() {
    let body = "{ val source = Guard(); val destination = source; tick() }";
    for drops in plans(&format!("{HEADER}fun run(): Unit {body}")) {
        assert_eq!(
            drops,
            [NamedDrop {
                name: "destination".into(),
                boundary: "statement",
                text: body.into()
            }]
        );
    }
}

#[test]
fn break_and_continue_cleanup_only_the_exited_scope() {
    for jump in ["break", "continue"] {
        let body = format!(
            "{{ val outer = Guard(); while (flag) {{ val inner = Guard(); {jump} }}; tick() }}"
        );
        for drops in plans(&format!("{HEADER}fun run(flag: Boolean): Unit {body}")) {
            assert_eq!(
                drops,
                [
                    NamedDrop {
                        name: "inner".into(),
                        boundary: "transfer",
                        text: jump.into()
                    },
                    NamedDrop {
                        name: "outer".into(),
                        boundary: "statement",
                        text: body.clone()
                    },
                ]
            );
        }
    }
}

#[test]
fn owned_resource_parameter_is_lexical_and_borrow_parameter_has_no_cleanup() {
    let body = "{ tick() }";
    for drops in plans(&format!(
        "{HEADER}fun run(own owned: Guard, borrowed: Guard): Unit {body}"
    )) {
        assert_eq!(
            drops,
            [NamedDrop {
                name: "owned".into(),
                boundary: "statement",
                text: body.into()
            }]
        );
    }
}

#[test]
fn recursive_resource_fields_inherit_lexical_cleanup() {
    let body = "{ val holder = Holder(Guard()); tick() }";
    for drops in plans(&format!(
        "{HEADER}class Holder(val resource: Guard)\nfun run(): Unit {body}"
    )) {
        assert_eq!(
            drops,
            [NamedDrop {
                name: "holder".into(),
                boundary: "statement",
                text: body.into()
            }]
        );
    }
}

#[test]
fn deinit_cannot_consume_this_or_move_a_field() {
    for body in ["val stolen = this", "val stolen = this.payload"] {
        for codes in unit_plans::consume_rejection_codes(&format!(
            "class Payload {{}}\nclass Guard(val payload: Payload) {{ deinit() {{ {body} }} }}"
        )) {
            assert!(
                codes.iter().any(|code| code == "L0133" || code == "L0132"),
                "body={body}, codes={codes:?}"
            );
        }
    }
}

#[test]
fn nested_scope_releases_its_resource_without_shortening_the_outer_scope() {
    let inner = "{ val inner = Guard(); tick() }";
    let body = format!("{{ val outer = Guard(); if (flag) {inner}; tick() }}");
    for drops in plans(&format!("{HEADER}fun run(flag: Boolean): Unit {body}")) {
        assert_eq!(
            drops,
            [
                NamedDrop {
                    name: "inner".into(),
                    boundary: "statement",
                    text: inner.into()
                },
                NamedDrop {
                    name: "outer".into(),
                    boundary: "statement",
                    text: body.clone()
                },
            ]
        );
    }
}

#[test]
fn replacement_releases_the_old_resource_then_keeps_declaration_cleanup_order() {
    let body = "{ var first = Guard(); val second = Guard(); first = Guard(); tick() }";
    for drops in plans(&format!("{HEADER}fun run(): Unit {body}")) {
        assert_eq!(
            drops
                .iter()
                .map(|drop| drop.name.as_str())
                .collect::<Vec<_>>(),
            ["first", "second", "first"]
        );
        assert_eq!(drops[0].boundary, "expression");
        assert_eq!(drops[0].text, "Guard()");
        assert_eq!(drops[1].text, body);
        assert_eq!(drops[2].text, body);
    }
}

#[test]
fn unit_conditional_resource_move_is_deferred_instead_of_released_early_or_lost() {
    let text = format!(
        "{HEADER}fun consume(own consumed: Guard): Unit {{}}\nfun run(flag: Boolean): Unit {{ val guard = Guard(); if (flag) {{ consume(guard) }}; tick() }}"
    );
    assert_eq!(
        unit_plans::resource_lifetime_deferrals(&text, Some("if (flag) { consume(guard) }"), &[]),
        [true, true]
    );
}

#[test]
fn asymmetric_observable_resource_at_common_return_defers_in_unit_ownership() {
    // Adapt the kernel cleanup-conditional-after-join witness, retaining
    // the unrelated owner and giving both arms a single explicit return.
    let program = |branch: &str| {
        format!(
            r#"class Resource(val name: String) {{
    deinit() {{ println(this.name) }}
}}
fun consume(own consumed: Resource): Unit {{ println("consume") }}
fun atJoin(flag: Boolean): Unit {{
    val original = Resource("original")
    val unrelated = Resource("unrelated")
    {branch}
    println("join")
    return
}}
fun main(): Unit {{
    atJoin(true)
    atJoin(false)
}}"#
        )
    };
    // Vary the moved side to discriminate a join mismatch from a problem
    // restricted to the then arm or to the implicit else path. Drops for
    // the consumed formal in its callee, print literals, and the unaffected
    // owner remain valid; the asymmetric original must not publish a drop.
    for branch in [
        r#"if (flag) { consume(original) } else { println("retain") }"#,
        r#"if (flag) { println("retain") } else { consume(original) }"#,
    ] {
        assert_eq!(
            unit_plans::resource_lifetime_deferrals(
                &program(branch),
                Some(branch),
                &[
                    (
                        "temporary-call-return",
                        r#""consume""#,
                        r#"println("consume")"#
                    ),
                    (
                        "named-after-statement",
                        "consumed",
                        r#"{ println("consume") }"#
                    ),
                    (
                        "temporary-call-return",
                        r#""retain""#,
                        r#"println("retain")"#
                    ),
                    ("temporary-call-return", r#""join""#, r#"println("join")"#),
                    ("named-control-transfer", "unrelated", "return"),
                ],
            ),
            [true, true],
            "{branch}"
        );
    }

    // Both symmetric ownership controls must pass in both layouts. Check
    // the same common return, not just the absence of a diagnostic.
    for (branch, expected) in [
        (
            r#"if (flag) { consume(original) } else { consume(original) }"#,
            &["unrelated"][..],
        ),
        (
            r#"if (flag) { println("then") } else { println("else") }"#,
            &["unrelated", "original"][..],
        ),
    ] {
        for drops in plans(&program(branch)) {
            let at_return = drops
                .iter()
                .filter(|drop| drop.boundary == "transfer" && drop.text == "return")
                .map(|drop| drop.name.as_str())
                .collect::<Vec<_>>();
            assert_eq!(at_return, expected, "{branch}: {drops:?}");
        }
    }
}

#[test]
fn loop_carried_resource_consumption_is_deferred_instead_of_dropped_twice() {
    let text = format!(
        "{HEADER}fun consume(own consumed: Guard): Unit {{}}\nfun run(flag: Boolean): Unit {{ val guard = Guard(); while (flag) {{ consume(guard); break }}; tick() }}"
    );
    assert_eq!(
        unit_plans::resource_lifetime_deferrals(&text, None, &[]),
        [true, true]
    );
}

#[test]
fn deinit_body_has_lexical_locals_without_owning_this() {
    let deinit_body = "{ val nested = Guard(); tick() }";
    let run_body = "{ val owner = Owner(); tick() }";
    for drops in plans(&format!(
        "{HEADER}class Owner {{ deinit() {deinit_body} }}\nfun run(): Unit {run_body}"
    )) {
        assert_eq!(
            drops,
            [
                NamedDrop {
                    name: "nested".into(),
                    boundary: "statement",
                    text: deinit_body.into()
                },
                NamedDrop {
                    name: "owner".into(),
                    boundary: "statement",
                    text: run_body.into()
                },
            ]
        );
    }
}

#[test]
fn unit_resource_fields_keep_their_lexical_lifetime_across_source_files() {
    let mut sources = SourceMap::new();
    let definitions = sources
        .add_source(
            "resources.ko",
            "class Guard { deinit() {} }\nclass Holder(val guard: Guard)",
        )
        .unwrap();
    let definitions_file = parse_file(&sources, &lex(&sources, definitions).unwrap()).unwrap();
    let body = "{ val holder = Holder(Guard()); tick() }";
    let consumer = sources
        .add_source(
            "consumer.ko",
            format!("fun tick(): Unit {{}}\nfun run(): Unit {body}"),
        )
        .unwrap();
    let consumer_file = parse_file(&sources, &lex(&sources, consumer).unwrap()).unwrap();
    let inputs = [
        SourceUnitInput::new("root", "resources.ko", definitions, &definitions_file),
        SourceUnitInput::new("root", "consumer.ko", consumer, &consumer_file),
    ];
    let (name_env, type_env) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_env)
        .unwrap()
        .validate()
        .unwrap();
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_env, &typed).unwrap();
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    let drops = owned
        .drops()
        .iter()
        .filter(|drop| matches!(drop.target(), UnitDropTarget::Named(_)))
        .collect::<Vec<_>>();
    assert_eq!(drops.len(), 1, "{drops:?}");
    let UnitDropPoint::AfterStatement(statement) = drops[0].point() else {
        panic!("not a lexical drop: {drops:?}");
    };
    assert_eq!(
        sources
            .slice(
                consumer_file
                    .ast()
                    .statements()
                    .get(statement.statement())
                    .unwrap()
                    .span()
            )
            .unwrap(),
        body
    );
    assert_eq!(
        names.names().index().source_units()[statement.source_unit().index()].source_id(),
        consumer
    );
}

#[test]
fn known_memory_closures_remain_asap_when_an_unrelated_resource_is_declared() {
    for (initialization, read) in [
        ("val value = \"memory\"", "println(value)"),
        ("val value = listOf(\"memory\")", "inspectList(value)"),
    ] {
        let text = format!(
            "{HEADER}fun inspectList(value: List<String>): Unit {{}}\nfun run(): Unit {{ {initialization}; val callback: move () -> Unit = move {{ {read} }}; callback(); tick() }}"
        );
        for drops in plans(&text) {
            let callback = drops
                .iter()
                .filter(|drop| drop.name == "callback")
                .collect::<Vec<_>>();
            assert_eq!(callback.len(), 1, "{drops:?}");
            assert_eq!(callback[0].boundary, "call", "{drops:?}");
            assert_eq!(callback[0].text, "callback()");
        }
    }
}

#[test]
fn concrete_memory_generic_remains_asap_when_an_unrelated_resource_is_declared() {
    let text = format!(
        "{HEADER}class Holder<T>(val value: T)\nfun run(): Unit {{ val holder = Holder(\"memory\"); tick() }}"
    );
    for drops in plans(&text) {
        assert_eq!(
            drops,
            [NamedDrop {
                name: "holder".into(),
                boundary: "statement",
                text: "val holder = Holder(\"memory\")".into()
            }]
        );
    }
}

#[test]
fn owned_resource_capture_keeps_the_environment_until_its_lexical_end() {
    let body = "{ val guard = Guard(); val callback: move () -> Unit = move { inspect(guard) }; callback(); tick() }";
    for drops in plans(&format!("{HEADER}fun run(): Unit {body}")) {
        assert_eq!(
            drops,
            [NamedDrop {
                name: "callback".into(),
                boundary: "statement",
                text: body.into()
            }]
        );
    }
}
