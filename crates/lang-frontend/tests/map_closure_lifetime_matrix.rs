//! New Guide-derived obligations, not a reconstruction/equivalence claim for historical active20/10.
#[path = "support/map_replacement_shared.rs"]
mod replacement;
#[path = "support/closure_safety.rs"]
mod support;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::*,
    source::SourceMap,
    type_checking::{UnitExpressionId, UnitStatementId},
};
use replacement::{expression, inspect_exit, old_declaration, replacement_body};
use support::{Case, Facts, observe, observe_with};

fn rejected(body: String, code: &'static str, needle: &'static str, primary: &'static str) -> Case {
    Case {
        body,
        rejected: Some((code, needle, primary)),
    }
}
fn both(case: Case) {
    let results = [false, true].map(|rooted| observe(&case, rooted));
    assert!(
        results.iter().all(|r| matches!(r, Ok(true))),
        "source={}\n{results:#?}",
        case.body
    );
}

#[test]
fn key_and_value_closure_return_cannot_outlive_provider() {
    for (component, lambda) in [("key", "{ read(key) }"), ("value", "{ read(value) }")] {
        both(rejected(
            format!(
                "fun run(source: Map<String, String>): () -> Unit {{ for ((key,value) in source) {{ return ({lambda}) }}; return ({{}}) }}"
            ),
            "L0137",
            lambda,
            lambda,
        ));
        println!("MAP OBLIGATION return-escape component={component} single+unit");
    }
}

#[test]
fn key_and_value_closure_assignment_cannot_outlive_loop() {
    for (component, lambda) in [("key", "{ read(key) }"), ("value", "{ read(value) }")] {
        for transfer in ["", "break", "continue"] {
            both(rejected(
                format!(
                    "fun run(source: Map<String, String>): Unit {{ var saved: () -> Unit = {{}}; for ((key,value) in source) {{ saved = ({lambda}); {transfer} }}; saved() }}"
                ),
                "L0137",
                "in source)",
                "source",
            ));
            println!(
                "MAP OBLIGATION outer-local-escape component={component} transfer={transfer:?} single+unit"
            );
        }
    }
}

#[test]
fn active_source_rejects_mutation_relocation_move_and_drop() {
    for operation in [
        "source.put(\"k\".clone(), \"v\".clone())",
        "source.remove(\"k\")",
        "source.consume()",
        "release(source)",
    ] {
        both(rejected(
            format!(
                "fun release(own item: MutableMap<String,String>): Unit {{}}\nfun run(): Unit {{ var source = mutableMapOf<String,String>(); for ((key,value) in source) {{ val saved: () -> Unit = {{ read(value) }}; {operation}; saved() }} }}"
            ),
            "L0135",
            operation,
            "source",
        ));
        println!("MAP OBLIGATION active-source operation={operation} single+unit");
    }
}

#[test]
fn return_operand_must_be_delivered_before_source_release() {
    both(rejected("fun release(own item: MutableMap<String,String>): Int { return 7 }\nfun run(own source: MutableMap<String,String>): Int { for ((key,value) in source) { val saved: () -> Unit = { read(value) }; saved(); return release(source) }; return 0 }".into(), "L0135", "release(source)", "source"));
}

fn inspect(
    sources: &SourceMap,
    facts: Facts<'_>,
    component: &str,
    transfer: &str,
) -> Result<(), String> {
    let new_text = if component == "value" {
        "{ read(value) }"
    } else {
        "{ read(key) }"
    };
    let old_text = if component == "value" {
        "{ read(key) }"
    } else {
        "{ read(value) }"
    };
    let Facts(file, names, owned) = facts;
    let [unit] = names.names().source_units() else {
        panic!("one source unit")
    };
    let symbol = |name| {
        let items = unit
            .resolution()
            .symbols()
            .iter()
            .filter(|s| s.name() == name && (name == "saved" || s.kind() == SymbolKind::ForBinding))
            .collect::<Vec<_>>();
        let [item] = items.as_slice() else {
            panic!("unique real unit For binding {name}")
        };
        names
            .names()
            .references()
            .iter()
            .find_map(|r| match r.target() {
                UnitReferenceTarget::Symbol(s)
                    if s.source_unit() == unit.source_unit() && s.symbol() == item.id() =>
                {
                    Some(*s)
                }
                _ => None,
            })
            .expect("qualified symbol from actual reference")
    };
    let old = expression(sources, file, old_text);
    let new = expression(sources, file, new_text);
    let old_point = UnitDropPoint::AfterStatement(UnitStatementId::new(
        unit.source_unit(),
        old_declaration(sources, file),
    ));
    let saved = symbol("saved");
    inspect_exit!(
        owned,
        UnitExpressionId::new(unit.source_unit(), new),
        UnitExpressionId::new(unit.source_unit(), old),
        symbol("key"),
        symbol("value"),
        UnitClosureCaptureSource::Symbol,
        UnitIterationCleanupAction,
        UnitIterationExitKind,
        UnitDropPoint,
        component,
        transfer,
        saved,
        old_point,
        UnitExpressionId::new(unit.source_unit(), expression(sources, file, "saved()")),
        UnitDropTarget
    );
    // Unit records the capture end as metadata before the environment
    // drop; neither may move past the component cleanup. This is not
    // the dynamic instance/slot proof retained in the legacy branch.
    let exit = owned.map_iterations()[0]
        .exits()
        .iter()
        .find(|exit| {
            matches!(
                exit.kind(),
                UnitIterationExitKind::Break(_)
                    | UnitIterationExitKind::Continue(_)
                    | UnitIterationExitKind::Return(_)
            )
        })
        .expect("jump exit");
    let new = UnitExpressionId::new(unit.source_unit(), new);
    let value = symbol("value");
    let relevant = exit
        .actions()
        .iter()
        .filter_map(|action| match action {
            UnitIterationCleanupAction::EndCaptureLoan { closure, .. } if *closure == new => {
                Some("capture end")
            }
            UnitIterationCleanupAction::Drop(drop)
                if drop.target() == UnitDropTarget::Named(saved)
                    && drop.point() == exit.point() =>
            {
                Some("environment drop")
            }
            UnitIterationCleanupAction::EndBinding { symbol, .. } if *symbol == value => {
                Some("value end")
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        relevant,
        ["capture end", "environment drop", "value end"],
        "{exit:?}"
    );
    Ok(())
}

#[test]
fn replacement_capture_ends_before_components_on_break_continue_and_return() {
    for component in ["key", "value"] {
        for transfer in ["break", "continue", "return"] {
            let case = Case {
                body: replacement_body(component, transfer),
                rejected: None,
            };
            let results = [false, true].map(|rooted| {
                observe_with(&case, rooted, |sources, facts| {
                    inspect(sources, facts, component, transfer)
                })
            });
            assert!(
                results.iter().all(|r| matches!(r, Ok(true))),
                "component={component} transfer={transfer}: {results:#?}"
            );
        }
    }
}

#[test]
fn last_use_and_break_restore_mutable_source_permissions() {
    both(Case { body:"fun run(): Unit { var source = mutableMapOf<String,String>(); for ((key,value) in source) { val saved: () -> Unit = { read(value) }; saved(); break }; source.put(\"later\".clone(), \"value\".clone()); source.remove(\"later\"); val result = source.consume() }".into(), rejected:None });
}

#[test]
fn move_outer_cannot_hide_key_or_value_borrow_on_return_or_value_delivery() {
    let mut results = Vec::new();
    for component in ["key", "value"] {
        for returning in [false, true] {
            let ending = if returning {
                "return outer"
            } else {
                "deliver(outer)"
            };
            let result = if returning { "move () -> Unit" } else { "Unit" };
            let tail = if returning { "return (move {})" } else { "" };
            let case = rejected(
                format!(
                    "fun deliver(own action: move () -> Unit): Unit {{}}\nfun run(source: Map<String,String>): {result} {{ for ((key,value) in source) {{ val inner: () -> Unit = {{ read({component}) }}; val outer: move () -> Unit = move {{ inner() }}; {ending} }}; {tail} }}"
                ),
                "L0137",
                if returning {
                    "return outer"
                } else {
                    "deliver(outer)"
                },
                "outer",
            );
            for rooted in [false, true] {
                results.push((component, returning, rooted, observe(&case, rooted)));
            }
            println!(
                "MAP OBLIGATION hidden-borrow component={component} return={returning} single+unit"
            );
        }
    }
    assert_eq!(results.len(), 8);
    assert!(
        results.iter().all(|r| matches!(r.3, Ok(true))),
        "{results:#?}"
    );
}

#[test]
fn move_outer_with_component_borrow_can_finish_in_current_body() {
    for component in ["key", "value"] {
        let case = Case {
            body: format!(
                "fun run(source: Map<String,String>): Unit {{ for ((key,value) in source) {{ val inner: () -> Unit = {{ read({component}) }}; val outer: move () -> Unit = move {{ inner() }}; outer(); break }} }}"
            ),
            rejected: None,
        };
        both(case);
        println!("MAP OBLIGATION nested-same-body component={component} single+unit");
    }
}

#[test]
fn nested_outer_holds_source_until_its_last_use_then_releases_it() {
    both(rejected("fun run(own source: String): Unit { val inner: () -> Unit = { read(source) }; val outer: move () -> Unit = move { inner() }; take(source); outer() }".into(), "L0135", "take(source)", "source"));
    both(Case { body:"fun run(own source: String): Unit { val inner: () -> Unit = { read(source) }; val outer: move () -> Unit = move { inner() }; outer(); take(source) }".into(), rejected:None });
}

#[test]
fn branch_selected_nested_map_borrow_cannot_escape() {
    let mut results = Vec::new();
    for component in ["key", "value"] {
        let case = rejected(
            format!(
                "fun deliver(own action: move () -> Unit): Unit {{}}\nfun run(source: Map<String,String>, flag: Boolean): Unit {{ for ((key,value) in source) {{ val inner: () -> Unit = {{ read({component}) }}; var outer: move () -> Unit = move {{}}; if(flag) {{outer=(move {{inner()}})}} else {{outer=(move {{}})}}; deliver(outer) }} }}"
            ),
            "L0137",
            "deliver(outer)",
            "outer",
        );
        for rooted in [false, true] {
            results.push((component, rooted, observe(&case, rooted)));
        }
    }
    assert!(
        results.iter().all(|r| matches!(r.2, Ok(true))),
        "{results:#?}"
    );
}

#[test]
fn captured_environment_is_frozen_before_source_rebinding() {
    for component in ["key", "value"] {
        both(rejected(
            format!(
                "fun deliver(own action: move () -> Unit): Unit {{}}\nfun run(source: Map<String,String>): Unit {{ for ((key,value) in source) {{var inner: () -> Unit = {{read({component})}}; val outer: move () -> Unit = move {{inner()}}; inner=({{}}); deliver(outer); inner()}} }}"
            ),
            "L0137",
            "deliver(outer)",
            "outer",
        ));
        both(Case {
            body: format!(
                "fun deliver(own action: move () -> Unit): Unit {{}}\nfun run(source: Map<String,String>): Unit {{ for ((key,value) in source) {{var inner: () -> Unit = {{}}; val outer: move () -> Unit = move {{inner()}}; inner=({{read({component})}}); deliver(outer); inner()}} }}"
            ),
            rejected: None,
        });
    }
}

#[test]
fn direct_and_three_level_environments_cannot_hide_map_borrows() {
    for component in ["key", "value"] {
        both(rejected(
            format!(
                "fun deliver(own action: move () -> Unit): Unit {{}}\nfun run(source: Map<String,String>): Unit {{ for ((key,value) in source) {{val inner: () -> Unit = {{read({component})}}; deliver(move {{inner()}})}} }}"
            ),
            "L0137",
            "move {inner()}",
            "move {inner()}",
        ));
        both(rejected(
            format!(
                "fun deliver(own action: move () -> Unit): Unit {{}}\nfun run(source: Map<String,String>): Unit {{ for ((key,value) in source) {{val inner: () -> Unit = {{read({component})}}; val middle: move () -> Unit = move {{inner()}}; val outer: move () -> Unit = move {{middle()}}; deliver(outer)}} }}"
            ),
            "L0137",
            "deliver(outer)",
            "outer",
        ));
    }
}

#[test]
fn conditional_initializer_keeps_all_origins_and_legal_last_use() {
    for component in ["key", "value"] {
        both(rejected(
            format!(
                "fun deliver(own action: move () -> Unit): Unit {{}}\nfun run(source: Map<String,String>, flag: Boolean): Unit {{for((key,value) in source) {{val inner: () -> Unit = {{read({component})}}; val outer: move () -> Unit = if(flag) move {{inner()}} else move {{}}; deliver(outer)}} }}"
            ),
            "L0137",
            "deliver(outer)",
            "outer",
        ));
        both(Case {
            body: format!(
                "fun run(source: Map<String,String>, flag: Boolean): Unit {{for((key,value) in source) {{val inner: () -> Unit = {{read({component})}}; val outer: move () -> Unit = if(flag) move {{inner()}} else move {{}}; outer(); break}} }}"
            ),
            rejected: None,
        });
    }
}

#[test]
fn live_move_outer_cannot_carry_component_borrow_over_iteration_boundaries() {
    for component in ["key", "value"] {
        for transfer in ["", "break", "continue"] {
            both(rejected(
                format!(
                    "fun run(source: Map<String,String>): Unit {{var escaped: move () -> Unit = move {{}}; for((key,value) in source) {{val inner: () -> Unit = {{read({component})}}; escaped=(move {{inner()}}); {transfer}}}; escaped()}}"
                ),
                "L0137",
                "in source)",
                "source",
            ));
        }
    }
}

#[test]
fn branch_selected_nested_owned_source_releases_after_call() {
    for initializer in [true, false] {
        let select = if initializer {
            "val outer: move () -> Unit = if(flag) move {inner()} else move {}"
        } else {
            "var outer: move () -> Unit = move {}; if(flag) {outer=(move {inner()})} else {outer=(move {})}"
        };
        both(Case {
            body: format!(
                "fun run(own source: String, flag: Boolean): Unit {{val inner: () -> Unit = {{read(source)}}; {select}; outer(); take(source)}}"
            ),
            rejected: None,
        });
    }
}

#[test]
fn control_tail_local_hands_environment_to_result_before_scope_end() {
    for control in [
        "if(flag) {val local: () -> Unit = {read(source)}; local} else ({})",
        "when {flag -> {val local: () -> Unit = {read(source)}; local}; else -> ({})}",
    ] {
        both(Case {
            body: format!(
                "fun run(own source: String, flag: Boolean): Unit {{val outer: () -> Unit = {control}; outer(); take(source)}}"
            ),
            rejected: None,
        });
    }
}

#[test]
fn evaluated_callee_keeps_capture_across_control_arguments() {
    for control in ["if(flag) 1 else 2", "when {flag -> 1; else -> 2}"] {
        both(rejected(
            format!(
                "fun release(own item: String): Int {{return 0}}\nfun run(own source: String, flag: Boolean): Unit {{val action: (Int,Int) -> Unit = {{a,b->read(source)}}; action({control},release(source))}}"
            ),
            "L0135",
            "release(source)",
            "source",
        ));
    }
}

#[test]
fn temporary_control_tail_borrow_argument_releases_after_call() {
    for control in [
        "if(flag) {val local: () -> Unit = {read(source)}; local} else ({})",
        "when {flag -> {val local: () -> Unit = {read(source)}; local}; else -> ({})}",
    ] {
        both(Case {
            body: format!(
                "fun apply(action: () -> Unit): Unit {{}}\nfun run(own source: String, flag: Boolean): Unit {{apply({control}); take(source)}}"
            ),
            rejected: None,
        });
    }
}
