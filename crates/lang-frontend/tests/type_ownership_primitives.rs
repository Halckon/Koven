//! SPEC-0232：replace / swap 的 Phase 2 intrinsic 身份与事务事实。

use lang_frontend::{
    ast::ExpressionId,
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::{Expression, ParsedFile, parse_file},
    source::{SourceId, SourceMap},
    type_checking::{
        BuiltinType, CompilationUnitTypes, FinalTypeAdmissionError, OwnershipPrimitiveKind,
        ParameterMode, UnitCallTarget, UnitTypeKind, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

fn parse(sources: &mut SourceMap, name: &str, text: &str) -> (SourceId, ParsedFile) {
    let source = sources.add_source(name, text).expect("source");
    let file = parse_file(sources, &lex(sources, source).expect("lex")).expect("parse");
    assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    (source, file)
}

fn unit(texts: &[(&str, &str)], reverse: bool) -> CompilationUnitTypes {
    unit_with_contract(texts, reverse, |_| {})
}

fn unit_with_contract(
    texts: &[(&str, &str)],
    reverse: bool,
    assert_contract: impl Fn(&CompilationUnitTypes),
) -> CompilationUnitTypes {
    let mut sources = SourceMap::new();
    let files = texts
        .iter()
        .map(|(path, text)| parse(&mut sources, path, text))
        .collect::<Vec<_>>();
    let mut inputs = texts
        .iter()
        .zip(&files)
        .map(|((path, _), (source, file))| SourceUnitInput::new("root", path, *source, file))
        .collect::<Vec<_>>();
    if reverse {
        inputs.reverse();
    }
    let (names, environment) = standard_environments();
    let observe = |inputs: &[SourceUnitInput<'_>]| {
        let index = index_compilation_unit(&sources, inputs).expect("index");
        assert!(index.diagnostics().is_empty(), "{:?}", index.diagnostics());
        let names = resolve_compilation_unit_names(&sources, inputs, &index, &names)
            .expect("names")
            .validate()
            .expect("valid names");
        let typed =
            check_compilation_unit_types(&sources, inputs, &names, &environment).expect("types");
        // Do not equate basic validation with final admission, especially for deferred inputs.
        // Matching rooted/MemoryDocument rejection is not a successful-admission witness.
        let complete =
            match complete_compilation_unit_types(&sources, inputs, &names, &environment, &typed) {
                Ok(complete) => {
                    assert!(complete.is_same_analysis(&typed));
                    Ok(())
                }
                Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) => Err(diagnostics),
                Err(other) => panic!("internal final-admission failure: {other:?}"),
            };
        for fact in typed.ownership_primitives() {
            let indexed = names
                .names()
                .index()
                .source_units()
                .iter()
                .find(|source| source.id() == fact.expression().source_unit())
                .expect("fact's actual source unit");
            let (_, parsed) = files
                .iter()
                .find(|(source, _)| *source == indexed.source_id())
                .expect("fact's original parsed source");
            assert_eq!(typed.ownership_primitive(fact.expression()), Some(*fact));
            assert!(
                fact.operands()
                    .iter()
                    .all(|operand| operand.source_unit() == fact.expression().source_unit())
            );
            assert_eq!(
                fact.operands().map(|operand| operand.expression()),
                operands(parsed, fact.expression().expression()),
            );
            let call = typed
                .call(fact.expression())
                .expect("primitive call identity");
            assert!(matches!(
                call.instance().target(),
                UnitCallTarget::External(_)
            ));
            assert_eq!(call.instance().type_arguments(), &[fact.value_type()]);
            let expected_modes = match fact.kind() {
                OwnershipPrimitiveKind::Replace => [ParameterMode::Inout, ParameterMode::Value],
                OwnershipPrimitiveKind::Swap => [ParameterMode::Inout, ParameterMode::Inout],
            };
            assert_eq!(
                call.arguments()
                    .iter()
                    .map(|argument| argument.mode())
                    .collect::<Vec<_>>(),
                expected_modes
            );
        }
        // Contract callbacks borrow the original product retained for entry comparison.
        // Consuming validation in a callback checks a clone of that same product.
        assert_contract(&typed);
        (typed, complete)
    };
    let (rooted, complete) = observe(&inputs);
    if let [(source, file)] = files.as_slice() {
        // Only single-source cases acquire MemoryDocument. Genuine multifile witnesses
        // keep their rooted identities and input-order contracts unchanged.
        let memory_inputs = [SourceUnitInput::memory_document(*source, file)];
        let (memory, memory_complete) = observe(&memory_inputs);
        assert_eq!(rooted.diagnostics(), memory.diagnostics());
        assert_eq!(complete, memory_complete);
        assert_eq!(rooted.ownership_primitives(), memory.ownership_primitives());
        assert_eq!(rooted.calls(), memory.calls());
        assert_eq!(rooted.assignments(), memory.assignments());
    }
    rooted
}

fn operands(file: &ParsedFile, expression: ExpressionId) -> [ExpressionId; 2] {
    let Expression::Call { arguments, .. } =
        file.ast().expressions().get(expression).unwrap().payload()
    else {
        panic!("primitive is a call");
    };
    [arguments[0].value, arguments[1].value]
}

const BASIC: &str =
    "fun run(): Unit {\nvar a = 1\nvar b = 2\nval old = replace<Int>(&a, 3)\nswap(&a, &b)\n}";

#[test]
fn primitives_publish_exact_intrinsic_operands_and_call_contracts() {
    unit_with_contract(&[("primitives.ko", BASIC)], false, |typed| {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let facts = typed.ownership_primitives();
        assert_eq!(facts.len(), 2);
        assert_eq!(facts[0].kind(), OwnershipPrimitiveKind::Replace);
        assert_eq!(facts[1].kind(), OwnershipPrimitiveKind::Swap);
        // Resolve each value type in this entry's actual table, not by equal IDs
        // allocated by two independent analyses. AST/call contracts are checked above.
        for fact in facts {
            assert_eq!(
                typed.types().get(fact.value_type()),
                Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            );
        }
    });
}

#[test]
fn unit_primitives_keep_source_qualified_identity_and_input_order_independence() {
    let texts = [
        ("a.ko", BASIC),
        (
            "b.ko",
            "fun other(): Unit {\nvar a = 1\nvar b = 2\nval old = replace<Int>(&a, 3)\nswap(&a, &b)\n}",
        ),
    ];
    let forward = unit(&texts, false);
    let reverse = unit(&texts, true);
    assert!(
        forward.diagnostics().is_empty(),
        "{:?}",
        forward.diagnostics()
    );
    assert_eq!(
        forward.ownership_primitives(),
        reverse.ownership_primitives()
    );
    assert_eq!(forward.ownership_primitives().len(), 4);
    for fact in forward.ownership_primitives() {
        assert_eq!(forward.ownership_primitive(fact.expression()), Some(*fact));
        assert!(
            fact.operands()
                .iter()
                .all(|operand| operand.source_unit() == fact.expression().source_unit())
        );
        assert_eq!(
            forward.types().get(fact.value_type()),
            Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        );
        let call = forward
            .call(fact.expression())
            .expect("ordinary call contract");
        assert!(matches!(
            call.instance().target(),
            UnitCallTarget::External(_)
        ));
        assert_eq!(call.instance().type_arguments(), &[fact.value_type()]);
    }
    let facts = forward.ownership_primitives();
    assert_ne!(facts[0].expression(), facts[2].expression());
    assert_eq!(
        facts[0].expression().expression(),
        facts[2].expression().expression()
    );
    assert!(forward.validate().is_ok());
    assert!(reverse.validate().is_ok());
}

#[test]
fn source_functions_named_replace_and_swap_have_no_intrinsic_facts() {
    let text = "fun replace(value: Int): Int = value\nfun swap(value: Int): Int = value\nfun run(): Int = replace(swap(1))";
    unit_with_contract(&[("source.ko", text)], false, |typed| {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.calls().len(), 2);
        assert!(typed.ownership_primitives().is_empty());
        assert!(
            typed
                .calls()
                .iter()
                .all(|call| matches!(call.instance().target(), UnitCallTarget::Declaration(_)))
        );
        assert!(typed.clone().validate().is_ok());
    });
}

#[test]
fn imported_source_aliases_never_gain_intrinsic_identity() {
    let typed = unit(
        &[
            (
                "lib/api.ko",
                "package lib\nfun replace(value: Int): Int = value\nfun swap(value: Int): Int = value",
            ),
            (
                "app/main.ko",
                "package app\nimport lib.replace as exchange\nimport lib.swap\nfun run(): Int = exchange(swap(1))",
            ),
        ],
        false,
    );
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert!(typed.ownership_primitives().is_empty());
    assert_eq!(typed.calls().len(), 2);
    assert!(typed.validate().is_ok());
}

#[test]
fn invalid_primitives_do_not_publish_partial_facts() {
    for call in [
        "replace(&a)",
        "replace<Int, Int>(&a, 2)",
        "replace(place = &a, new = 2)",
        "replace(a, 2)",
        "replace(&a, &b)",
        "replace(&a, true)",
        "swap(&a)",
        "swap<Int, Int>(&a, &b)",
        "swap(a = &a, b = &b)",
        "swap(a, &b)",
        "swap(&a, b)",
        "swap(&a, &flag)",
    ] {
        let text = format!("fun run(): Unit {{\nvar a = 1\nvar b = 2\nvar flag = true\n{call}\n}}");
        unit_with_contract(&[("invalid.ko", &text)], false, |typed| {
            assert!(!typed.diagnostics().is_empty(), "{call}");
            assert!(typed.ownership_primitives().is_empty(), "{call}");
            assert!(typed.clone().validate().is_err(), "{call}");
        });
    }
}

#[test]
fn invalid_expected_result_does_not_publish_ownership_primitives() {
    let text = "fun run(): Unit {\nvar a = 1\nval wrong: Boolean = replace(&a, 2)\n}";
    unit_with_contract(&[("invalid.ko", text)], false, |typed| {
        assert!(!typed.diagnostics().is_empty());
        assert!(typed.ownership_primitives().is_empty());
        assert!(typed.clone().validate().is_err());
    });
}

#[test]
fn overload_trials_commit_each_nested_primitive_once() {
    let text = "fun choose(callback: () -> Int): Int = 1\nfun choose(callback: () -> String): String = \"text\"\nfun run(): Int {\nvar a = 1\nreturn choose({ replace(&a, 2) })\n}";
    unit_with_contract(&[("trial.ko", text)], false, |typed| {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.ownership_primitives().len(), 1);
        assert!(typed.clone().validate().is_ok());
    });
}

#[test]
fn failed_overload_trials_do_not_leak_nested_primitives() {
    let text = "fun choose(callback: () -> Boolean): Int = 1\nfun choose(callback: () -> String): String = \"text\"\nfun run(): Unit {\nvar a = 1\nchoose({ replace(&a, 2) })\n}";
    unit_with_contract(&[("trial.ko", text)], false, |typed| {
        assert!(!typed.diagnostics().is_empty());
        assert!(typed.ownership_primitives().is_empty());
        assert!(typed.clone().validate().is_err());
    });
}

#[test]
fn divergent_replace_preserves_static_primitive_and_call_identity() {
    let text = "fun run(): Unit {\nvar a = 1\nvar b = 2\nb = replace(&a, error(\"stop\"))\n}";
    unit_with_contract(&[("divergent.ko", text)], false, |typed| {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.ownership_primitives().len(), 1);
        assert!(
            typed
                .call(typed.ownership_primitives()[0].expression())
                .is_some()
        );
        assert_eq!(typed.assignments().len(), 1);
        assert!(typed.clone().validate().is_ok());
    });
}

#[test]
fn deferred_primitive_operands_do_not_publish_successful_contracts() {
    let text = "fun run(): Unit {\nvar a = 1 as Int\nreplace(&a, 2)\n}";
    unit_with_contract(&[("deferred.ko", text)], false, |typed| {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.ownership_primitives().is_empty());
        assert!(typed.calls().is_empty());
    });
}

#[test]
fn divergent_place_prefixes_preserve_replace_and_swap_structure() {
    for call in [
        "replace(&a[error(\"stop\")], 2)",
        "swap(&a[error(\"stop\")], &b)",
        "swap(&b, &a[error(\"stop\")])",
    ] {
        let text = format!("fun run(): Unit {{\nval a = arrayOf<Int>(1)\nvar b = 2\n{call}\n}}");
        unit_with_contract(&[("divergent.ko", &text)], false, |typed| {
            assert!(
                typed.diagnostics().is_empty(),
                "{call}: {:?}",
                typed.diagnostics()
            );
            assert_eq!(typed.ownership_primitives().len(), 1, "{call}");
            assert!(typed.clone().validate().is_ok(), "{call}");
        });
    }
}

#[test]
fn nominal_nullable_and_generic_values_keep_their_exact_exchange_type() {
    for text in [
        "class Item(val n: Int)\nfun run(): Unit {\nvar a = Item(1)\nvar b = Item(2)\nval old = replace(&a, Item(3))\nswap(&a, &b)\n}",
        "fun run(): Unit {\nvar a: Int? = 1\nvar b: Int? = 2\nval old = replace(&a, 3)\nswap(&a, &b)\n}",
        "fun <T> change(inout a: T, own b: T): T = replace<T>(&a, b)\nfun <T> exchange(inout a: T, inout b: T): Unit = swap<T>(&a, &b)",
    ] {
        unit_with_contract(&[("values.ko", text)], false, |typed| {
            assert!(
                typed.diagnostics().is_empty(),
                "{text}: {:?}",
                typed.diagnostics()
            );
            assert_eq!(typed.ownership_primitives().len(), 2);
            for fact in typed.ownership_primitives() {
                assert_eq!(
                    typed.expression_type(fact.operands()[0]),
                    Some(fact.value_type())
                );
                assert_eq!(
                    typed
                        .call(fact.expression())
                        .unwrap()
                        .instance()
                        .type_arguments(),
                    &[fact.value_type()]
                );
            }
            assert!(typed.clone().validate().is_ok(), "{text}");
        });
    }
}

#[test]
fn explicit_environment_binding_identifies_intrinsics_independent_of_spelling() {
    use lang_frontend::{
        name_resolution::NameEnvironment,
        type_checking::{IntrinsicCallable, TypeEnvironment},
    };

    let mut sources = SourceMap::new();
    let (source, file) = parse(
        &mut sources,
        "bound.ko",
        "fun run(): Int {\nvar a = 1\nreturn exchange(&a, 2)\n}",
    );
    let mut names = NameEnvironment::new();
    let int = names.declare_type("Int").unwrap();
    let external = names.declare_function("exchange").unwrap();
    let mut environment = TypeEnvironment::new(&names);
    environment.bind_builtin(int, BuiltinType::Int).unwrap();
    environment
        .bind_intrinsic_callable(external, IntrinsicCallable::Replace)
        .unwrap();
    for input in [
        SourceUnitInput::new("root", "bound.ko", source, &file),
        SourceUnitInput::memory_document(source, &file),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &environment).unwrap();
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.ownership_primitives().len(), 1);
        let fact = typed.ownership_primitives()[0];
        assert_eq!(fact.kind(), OwnershipPrimitiveKind::Replace);
        assert_eq!(
            typed.call(fact.expression()).unwrap().instance().target(),
            UnitCallTarget::External(external)
        );
        let [indexed] = names.names().index().source_units() else {
            panic!("one actual bound source");
        };
        assert_eq!(indexed.source_id(), source);
        assert_eq!(fact.expression().source_unit(), indexed.id());
        assert_eq!(
            fact.operands().map(|operand| operand.expression()),
            operands(&file, fact.expression().expression())
        );
        assert!(
            fact.operands()
                .iter()
                .all(|operand| operand.source_unit() == fact.expression().source_unit())
        );
        assert!(typed.validate().is_ok());
    }
}

#[test]
fn errors_anywhere_prevent_partial_primitive_table_publication() {
    let text = "fun run(): Unit {\nvar a = 1\nval old = replace(&a, 2)\nval wrong: Boolean = 3\n}";
    unit_with_contract(&[("invalid.ko", text)], false, |typed| {
        assert!(!typed.diagnostics().is_empty());
        assert!(typed.ownership_primitives().is_empty());
        assert_eq!(
            typed.calls().len(),
            1,
            "recovery call structure remains available"
        );
        assert!(typed.clone().validate().is_err());
    });
}

#[test]
fn closures_with_divergent_bodies_keep_static_primitive_identity() {
    for replacement in ["{ error(\"stop\") }", "({ error(\"stop\") })"] {
        let text = format!(
            "fun run(): Unit {{\nvar f: () -> Int = {{ 1 }}\nval old = replace(&f, {replacement})\n}}"
        );
        unit_with_contract(&[("closure.ko", &text)], false, |typed| {
            assert!(
                typed.diagnostics().is_empty(),
                "{replacement}: {:?}",
                typed.diagnostics()
            );
            assert_eq!(typed.ownership_primitives().len(), 1);
            assert!(typed.clone().validate().is_ok());
        });
    }
}

#[test]
fn short_circuit_operands_keep_nested_static_primitive_identity() {
    for replacement in [
        "true || replace(&other, error(\"stop\"))",
        "false && replace(&other, error(\"stop\"))",
        "condition || replace(&other, error(\"stop\"))",
    ] {
        let text = format!(
            "fun run(condition: Boolean): Unit {{\nvar flag = true\nvar other = true\nreplace(&flag, {replacement})\n}}"
        );
        unit_with_contract(&[("logical.ko", &text)], false, |typed| {
            assert!(
                typed.diagnostics().is_empty(),
                "{replacement}: {:?}",
                typed.diagnostics()
            );
            assert_eq!(typed.ownership_primitives().len(), 2);
            assert!(typed.clone().validate().is_ok());
        });
    }
}

#[test]
fn divergent_if_condition_preserves_static_primitive_identity() {
    let text = "fun run(): Unit {\nvar a = 1\nreplace(&a, if (error(\"stop\")) 2 else 3)\n}";
    unit_with_contract(&[("condition.ko", text)], false, |typed| {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.ownership_primitives().len(), 1);
        assert!(typed.clone().validate().is_ok());
    });
}

#[test]
fn rejected_primitive_with_a_deferred_operand_does_not_kill_the_narrowing() {
    for call in ["replace<Any>(&x, new = 0)", "swap<Any>(&x, other = &y)"] {
        let text = format!(
            "fun run(seed: Int?): Int {{
                 var x = seed
                 var y = seed
                 if (x != null) {{
                     {call}
                     return x
                 }}
                 return 0
             }}"
        );
        let typed = unit(&[("rejected-primitive.ko", &text)], false);
        assert_eq!(
            typed
                .diagnostics()
                .iter()
                .map(|diagnostic| diagnostic.code().to_string())
                .collect::<Vec<_>>(),
            ["L0120"],
            "{call}: {:?}",
            typed.diagnostics()
        );
        assert!(typed.ownership_primitives().is_empty());
    }
}

fn assert_rejected_primitive_recovery(
    text: &str,
    expected_codes: &[&str],
    expected_falls_through: bool,
) {
    let mut sources = SourceMap::new();
    let (_, parsed) = parse(&mut sources, "recovery.ko", text);
    unit_with_contract(&[("recovery.ko", text)], false, |typed| {
        let arity = typed
            .diagnostics()
            .iter()
            .find(|diagnostic| diagnostic.code().to_string() == "L0121")
            .expect("original argument arity rejection");
        let calls = parsed
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| {
                // This separate parse has a different SourceMap identity.
                // Match byte offsets only within this single-source fixture.
                node.span().start() == arity.primary_span().start()
                    && node.span().end() == arity.primary_span().end()
                    && matches!(node.payload(), Expression::Call { .. })
            })
            .collect::<Vec<_>>();
        assert_eq!(calls.len(), 1, "unique reparsed rejected call");
        let expression = typed
            .expression_types()
            .keys()
            .find(|id| id.expression() == calls[0].0)
            .copied()
            .expect("single-source rejected expression");
        assert_eq!(
            typed.expression_falls_through(expression),
            Some(expected_falls_through)
        );
        assert!(typed.ownership_primitives().is_empty());
        assert!(typed.call(expression).is_none());
        assert_eq!(
            typed
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect::<Vec<_>>(),
            expected_codes,
            "{text}"
        );
        if expected_codes.contains(&"L0084") {
            assert_eq!(
                text.get(
                    typed.diagnostics()[1].primary_span().start()
                        ..typed.diagnostics()[1].primary_span().end()
                ),
                Some("\"bad\"")
            );
        }
    });
}

fn assert_rejected_primitive_loop_exits(primitive: &str) {
    for (prefix, expected) in [
        ("0", vec!["L0121", "L0088"]),
        ("return 7", vec!["L0121"]),
        ("stop()", vec!["L0121"]),
        ("continue", vec!["L0121"]),
    ] {
        let text = format!(
            "fun stop(): Nothing = stop()\nfun run(): Int {{ loop {{ {primitive}({prefix}, break, 0) }} }}"
        );
        assert_rejected_primitive_recovery(&text, &expected, false);
    }
}

#[test]
fn rejected_replace_arity_does_not_publish_unreachable_loop_exits() {
    assert_rejected_primitive_loop_exits("replace");
}

#[test]
fn rejected_swap_arity_does_not_publish_unreachable_loop_exits() {
    assert_rejected_primitive_loop_exits("swap");
}

#[test]
fn rejected_primitive_arity_keeps_unreachable_suffix_diagnostics() {
    for primitive in ["replace", "swap"] {
        for (prefix, falls_through) in [("0", true), ("return 7", false), ("stop()", false)] {
            let text = format!(
                "fun stop(): Nothing = stop()\nfun run(): Int {{ {primitive}({prefix}, if (true) {{ val invalid: Int = \"bad\"; 0 }} else 0, 0); return 0 }}"
            );
            assert_rejected_primitive_recovery(&text, &["L0121", "L0084"], falls_through);
        }
    }
}

#[test]
fn diverging_primitive_operands_and_recovery_propagate_completion_in_unit() {
    let ok = "fun divergingReplaceValue(): Int {
                  var a = 1
                  replace(&a, return 1)
              }
              fun deadBreakInReplaceValue(): Int {
                  val xs = arrayOf<Int>(1)
                  loop { replace(&xs[return 2], break) }
              }
              fun deadBreakInSwapSecondOperand(): Int {
                  val xs = arrayOf<Int>(1, 2)
                  loop { swap(&xs[return 3], &xs[break]) }
              }";
    unit_with_contract(&[("flow_ok.ko", ok)], false, |typed| {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.clone().validate().is_ok());
    });

    let recovery = "fun invalidReplaceDivergingDoesNotCascade(): Int {
                        val wrong = replace(return 2, 3)
                    }
                    fun invalidSwapDivergingDoesNotCascade(): Int {
                        var b = 2
                        swap(return 3, &b)
                    }";
    unit_with_contract(&[("flow_recovery.ko", recovery)], false, |typed| {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(
            codes,
            ["L0122", "L0122", "L0084", "L0122", "L0122", "L0084"],
            "diverging primitive recovery must not cascade L0088: {codes:?}"
        );
    });

    let bad = "fun reachableBreakInReplace(): Int {
                   var a = 1
                   loop { replace(&a, break) }
               }
               fun reachableBreakInSwap(): Int {
                   val xs = arrayOf<Int>(1, 2)
                   loop { swap(&xs[0], &xs[break]) }
               }";
    unit_with_contract(&[("flow_bad.ko", bad)], false, |typed| {
        let codes: Vec<_> = typed
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(codes, ["L0088", "L0088"]);
    });
}
