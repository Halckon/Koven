//! SPEC-0027 所有权阶段边界与变量状态测试。

use std::{fs, path::Path};

use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_unit_names, analyze_unit_recovery},
    diagnostic::{Diagnostic, DiagnosticDetail},
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        OwnershipCheckingError, UnitDropPoint, UnitDropTarget, check_compilation_unit_ownership,
    },
    source::SourceMap,
    type_checking::check_compilation_unit_types,
};

#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

#[path = "support/borrow_rejection_unit.rs"]
mod borrow_rejection_unit;

#[path = "ownership_checking/non_null_unit.rs"]
mod non_null_unit;
#[path = "support/nullable_ownership_unit.rs"]
mod nullable_unit;

use parser_test_assertions::parse_file_twice;

#[path = "support/ownership_environment.rs"]
mod ownership_environment;
use ownership_environment::environments;

fn codes(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code().to_string())
        .collect()
}

#[test]
fn ownership_stage_preserves_source_identity_and_rejects_mismatched_inputs() {
    let mut sources = SourceMap::new();
    let first_source = sources
        .add_source(
            "first.ko",
            "class Item {}\nfun first(own item: Item): Unit {}",
        )
        .expect("first");
    let second_source = sources
        .add_source("second.ko", "fun second(n: Int): Int = n")
        .expect("second");
    let first = parse_file_twice(&sources, first_source, "first ownership source");
    let second = parse_file_twice(&sources, second_source, "second ownership source");
    let (environment, types) = environments();
    let (foreign_environment, foreign_types) = environments();

    for (first_input, second_input) in [
        (
            SourceUnitInput::memory_document(first_source, &first),
            SourceUnitInput::memory_document(second_source, &second),
        ),
        (
            SourceUnitInput::new("root", "first.ko", first_source, &first),
            SourceUnitInput::new("root", "second.ko", second_source, &second),
        ),
    ] {
        let first_inputs = [first_input];
        let second_inputs = [second_input];
        let first_index = index_compilation_unit(&sources, &first_inputs).unwrap();
        let second_index = index_compilation_unit(&sources, &second_inputs).unwrap();
        let names = |inputs: &[SourceUnitInput<'_>], index, env| {
            resolve_compilation_unit_names(&sources, inputs, index, env)
                .unwrap()
                .validate()
                .unwrap()
        };
        let first_names = names(&first_inputs, &first_index, &environment);
        let repeat_names = names(&first_inputs, &first_index, &environment);
        let foreign_names = names(&first_inputs, &first_index, &foreign_environment);
        let second_names = names(&second_inputs, &second_index, &environment);
        let first_typed =
            check_compilation_unit_types(&sources, &first_inputs, &first_names, &types)
                .unwrap()
                .validate()
                .unwrap();
        let repeated_typed =
            check_compilation_unit_types(&sources, &first_inputs, &first_names, &types)
                .unwrap()
                .validate()
                .unwrap();
        let repeated_names_typed =
            check_compilation_unit_types(&sources, &first_inputs, &repeat_names, &types)
                .unwrap()
                .validate()
                .unwrap();
        let foreign_typed =
            check_compilation_unit_types(&sources, &first_inputs, &foreign_names, &foreign_types)
                .unwrap()
                .validate()
                .unwrap();
        let second_typed =
            check_compilation_unit_types(&sources, &second_inputs, &second_names, &types)
                .unwrap()
                .validate()
                .unwrap();

        let checked = check_compilation_unit_ownership(
            &sources,
            &first_inputs,
            &first_names,
            &types,
            &first_typed,
        )
        .expect("ownership");
        assert!(checked.diagnostics().is_empty());
        assert!(checked.is_compatible_with(&first_typed));
        assert!(!checked.is_compatible_with(&repeated_typed));
        assert!(!checked.is_compatible_with(&foreign_typed));
        assert!(!checked.is_compatible_with(&repeated_names_typed));
        let [binding] = checked.bindings() else {
            panic!("one owned item parameter");
        };
        assert_eq!(
            binding.symbol().source_unit(),
            first_index.source_units()[0].id()
        );
        let span = binding.declaration_span();
        assert_eq!(span.source_id(), first_source);
        assert_eq!(sources.slice(span), Ok("own item: Item"));
        assert!(checked.validate().is_ok());

        let unrelated_map = SourceMap::new();
        for (map, inputs, names, env, typed) in [
            (&sources, &first_inputs, &second_names, &types, &first_typed),
            (&sources, &first_inputs, &first_names, &types, &second_typed),
            (&sources, &second_inputs, &first_names, &types, &first_typed),
            (
                &sources,
                &first_inputs,
                &first_names,
                &types,
                &foreign_typed,
            ),
            (
                &sources,
                &first_inputs,
                &first_names,
                &types,
                &repeated_names_typed,
            ),
            (
                &sources,
                &first_inputs,
                &first_names,
                &foreign_types,
                &first_typed,
            ),
            (
                &unrelated_map,
                &first_inputs,
                &first_names,
                &types,
                &first_typed,
            ),
        ] {
            assert!(matches!(
                check_compilation_unit_ownership(map, inputs, names, env, typed),
                Err(OwnershipCheckingError::MismatchedCompilationUnitTypes)
            ));
        }
    }
}

#[test]
fn value_delivery_moves_only_once_while_copy_and_borrow_preserve_sources() {
    for rooted in [false, true] {
        let checked =
            |text: &str| nullable_unit::checked(text, "ownership.ko", rooted, environments());

        let text = "class Resource {}\n\
                fun take(own item: Resource): Unit {}\n\
                fun create(): Resource\n\
                fun inspect(item: Resource): Unit {}\n\
                fun mutate(inout item: Resource): Unit {}\n\
                fun takeNumber(own item: Int): Unit {}\n\
                fun local(own input: Resource): Unit {\n\
                    val moved = input\n\
                    val after = take(input)\n\
                }\n\
                fun calls(own input: Resource): Unit {\n\
                    val first = take(input)\n\
                    val second = take(input)\n\
                    val third = take(input)\n\
                }\n\
                fun copy(number: Int): Unit {\n\
                    val first = number\n\
                    val second = number\n\
                    val firstCall = takeNumber(number)\n\
                    val secondCall = takeNumber(number)\n\
                }\n\
                fun temporary(): Unit {\n\
                    val first = take(create())\n\
                    val second = take(create())\n\
                }\n\
                fun borrows(own input: Resource): Unit {\n\
                    var local = input\n\
                    val first = inspect(local)\n\
                    val second = inspect(local)\n\
                    val third = mutate(&local)\n\
                    val fourth = take(local)\n\
                    val fifth = take(local)\n\
                }\n\
                fun reset(own input: Resource, own replacement: Resource): Unit {\n\
                    var local = input\n\
                    val first = take(local)\n\
                    block { local = replacement }\n\
                    val second = take(local)\n\
                    val third = take(local)\n\
                    block { local = local }\n\
                    val fourth = take(local)\n\
                }";
        let (sources, _, checked) = checked(text);
        assert_eq!(codes(checked.diagnostics()), vec!["L0131"; 7]);
        let expected_primaries = [
            "input", "input", "input", "local", "local", "local", "local",
        ];
        for (diagnostic, expected) in checked.diagnostics().iter().zip(expected_primaries) {
            assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), expected);
            let label = diagnostic
                .details()
                .iter()
                .find_map(|detail| match detail {
                    DiagnosticDetail::Label(label) => Some(label.span()),
                    DiagnosticDetail::Note(_) | DiagnosticDetail::Help(_) => None,
                })
                .expect("move label");
            assert_eq!(sources.slice(label).unwrap(), expected);
        }
    }
}

#[test]
fn error_nodes_do_not_create_ownership_cascades() {
    let text = "class Resource {}\n\
                fun broken(input: Resource): Unit {\n\
                    val missing =\n\
                }";
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let source = sources.add_source("ownership-error.ko", text).unwrap();
        let descriptor = if rooted {
            UnitSourceDescriptor::new("root", "ownership-error.ko", source)
        } else {
            UnitSourceDescriptor::memory_document(source)
        };
        let (environment, types) = environments();
        let names = analyze_unit_names(sources, vec![descriptor], environment).unwrap();
        let [parsed] = names.parsed_files() else {
            panic!("one malformed source");
        };
        assert_eq!(parsed.source_id(), source);
        assert!(!parsed.diagnostics().is_empty());
        assert_eq!(names.names().index().diagnostics(), parsed.diagnostics());
        let (_, owned) = analyze_unit_recovery(&names, &types).expect("Unit recovery");
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    }
}

#[test]
fn control_flow_joins_possible_moves_but_ignores_returning_paths() {
    for rooted in [false, true] {
        let checked =
            |text: &str| nullable_unit::checked(text, "ownership.ko", rooted, environments());

        let text = "class Resource {}\n\
                fun take(own item: Resource): Unit {}\n\
                fun branch(flag: Boolean, own input: Resource): Unit {\n\
                    if (flag) { take(input) }\n\
                    take(input)\n\
                }\n\
                fun choose(number: Int, own input: Resource): Unit {\n\
                    when (number) {\n\
                        0 -> take(input)\n\
                        else -> {}\n\
                    }\n\
                    take(input)\n\
                }\n\
                fun looping(flag: Boolean, own input: Resource): Unit {\n\
                    while (flag) {\n\
                        take(input)\n\
                        break\n\
                    }\n\
                    take(input)\n\
                }\n\
                fun terminating(flag: Boolean, own input: Resource): Resource {\n\
                    if (flag) { return input }\n\
                    return input\n\
                }";
        let (sources, _, checked) = checked(text);
        assert_eq!(codes(checked.diagnostics()), vec!["L0131"; 3]);
        for diagnostic in checked.diagnostics() {
            assert_eq!(sources.slice(diagnostic.primary_span()).unwrap(), "input");
        }
    }
}

#[test]
fn shadowed_symbols_keep_independent_move_origins() {
    let text = "class Resource {}\n\
                fun take(own item: Resource): Unit {}\n\
                fun shadow(own input: Resource): Unit {\n\
                    block {\n\
                        val input = input\n\
                        val first = take(input)\n\
                        val second = take(input)\n\
                    }\n\
                    val outer = take(input)\n\
                }";
    for rooted in [false, true] {
        let (sources, checked) =
            borrow_rejection_unit::checked(text, "ownership.ko", rooted, environments());
        assert_eq!(codes(checked.diagnostics()), ["L0131", "L0131"]);

        let outer_origin = text.find("val input = input").unwrap() + "val input = ".len();
        let inner_origin =
            text.find("val first = take(input)").unwrap() + "val first = take(".len();
        let inner_use = text.find("val second = take(input)").unwrap() + "val second = take(".len();
        let outer_use = text.find("val outer = take(input)").unwrap() + "val outer = take(".len();
        for (diagnostic, primary, origin) in [
            (&checked.diagnostics()[0], inner_use, inner_origin),
            (&checked.diagnostics()[1], outer_use, outer_origin),
        ] {
            assert_eq!(
                (
                    diagnostic.primary_span().start(),
                    diagnostic.primary_span().end()
                ),
                (primary, primary + "input".len())
            );
            let label = diagnostic
                .details()
                .iter()
                .find_map(|detail| match detail {
                    DiagnosticDetail::Label(label) => Some(label.span()),
                    DiagnosticDetail::Note(_) | DiagnosticDetail::Help(_) => None,
                })
                .expect("move label");
            assert_eq!(
                (label.start(), label.end()),
                (origin, origin + "input".len())
            );
            assert_eq!(sources.slice(label).unwrap(), "input");
        }
    }
}

#[test]
fn call_loans_apply_in_source_order_and_use_field_path_overlap() {
    for rooted in [false, true] {
        let checked =
            |text: &str| nullable_unit::checked(text, "ownership.ko", rooted, environments());

        let passing = "class Resource {}\n\
                   class Pair(var left: Resource, var right: Resource)\n\
                   fun readBoth(left: Resource, right: Resource): Unit {}\n\
                   fun mutateBoth(inout left: Resource, inout right: Resource): Unit {}\n\
                   fun valid(own pair: Pair): Unit {\n\
                       val first = readBoth(pair.left, pair.left)\n\
                       val second = mutateBoth(&pair.left, &pair.right)\n\
                   }";
        let (_, _, passing_checked) = checked(passing);
        assert!(
            passing_checked.diagnostics().is_empty(),
            "{:?}",
            passing_checked.diagnostics()
        );

        for failing in [
            "class Resource {}\nclass Pair(var left: Resource, var right: Resource)\nfun conflict(inout first: Resource, inout second: Resource): Unit {}\nfun bad(own pair: Pair): Unit { val result = conflict(&pair.left, &pair.left) }",
            "class Resource {}\nfun mixed(inout first: Resource, second: Resource): Unit {}\nfun bad(own input: Resource): Unit { var local = input\n val result = mixed(&local, local) }",
            "class Resource {}\nfun mixed(first: Resource, inout second: Resource): Unit {}\nfun bad(own input: Resource): Unit { var local = input\n val result = mixed(local, &local) }",
            "class Resource {}\nfun take(own input: Resource): Unit {}\nfun outer(first: Resource, own second: Unit): Unit {}\nfun bad(own input: Resource): Unit { var local = input\n val result = outer(local, take(local)) }",
        ] {
            let (_, _, checked) = checked(failing);
            assert_eq!(codes(checked.diagnostics()), ["L0135"]);
            assert!(
                checked.loans().is_empty(),
                "invalid plan must not be published"
            );
        }
    }
}

#[test]
fn non_owning_move_and_immutable_inout_have_dedicated_diagnostics() {
    let text = "class Resource {}\n\
                fun take(own item: Resource): Unit {}\n\
                fun mutate(inout item: Resource): Unit {}\n\
                fun borrowed(input: Resource): Unit { val result = take(input) }\n\
                fun exclusive(inout input: Resource): Resource = input\n\
                fun immutable(own input: Resource): Unit {\n\
                    val local = input\n\
                    val result = mutate(&local)\n\
                }\n\
                fun ownedParameter(own input: Resource): Unit { val result = mutate(&input) }\n\
                fun movedInout(own input: Resource): Unit {\n\
                    val moved = take(input)\n\
                    val invalid = mutate(&input)\n\
                }";
    for rooted in [false, true] {
        let (sources, checked) =
            borrow_rejection_unit::checked(text, "ownership.ko", rooted, environments());
        assert_eq!(
            codes(checked.diagnostics()),
            ["L0133", "L0133", "L0134", "L0134", "L0131"]
        );
        for diagnostic in checked.diagnostics() {
            assert!(
                matches!(
                    sources.slice(diagnostic.primary_span()).unwrap(),
                    "input" | "&"
                ),
                "{:?}",
                diagnostic
            );
            assert!(
                diagnostic
                    .details()
                    .iter()
                    .any(|detail| matches!(detail, DiagnosticDetail::Label(_)))
            );
        }
    }
}

#[test]
fn asap_drop_facts_cover_last_use_temporary_replacement_and_control_edges() {
    let text = "class Resource {}\n\
                fun create(): Resource\n\
                fun inspect(item: Resource): Unit {}\n\
                fun drops(flag: Boolean, own unusedParameter: Resource, own branchOwner: Resource): Unit {\n\
                    val unused = create()\n\
                    val used = create()\n\
                    val first = inspect(used)\n\
                    var replaced = create()\n\
                    block { replaced = create() }\n\
                    val temporary = inspect(create())\n\
                    if (flag) {\n\
                        val branchRead = inspect(branchOwner)\n\
                        val early = create()\n\
                        if (flag) { return }\n\
                        val after = inspect(early)\n\
                    } else {\n\
                        val branch = create()\n\
                    }\n\
                    while (flag) {\n\
                        val loopRead = inspect(replaced)\n\
                        break\n\
                    }\n\
                }";
    for rooted in [false, true] {
        let (sources, _, checked) =
            nullable_unit::checked(text, "ownership.ko", rooted, environments());
        assert!(
            checked.diagnostics().is_empty(),
            "{:?}",
            checked.diagnostics()
        );

        assert!(checked.deferred().is_empty(), "{:?}", checked.deferred());
        assert!(checked.clone().validate().is_ok());

        let named_origins = checked
            .drops()
            .iter()
            .filter_map(|fact| match fact.target() {
                UnitDropTarget::Named(_) => Some(sources.slice(fact.value_origin()).unwrap()),
                _ => None,
            })
            .collect::<Vec<_>>();
        for expected in [
            "unusedParameter",
            "unused",
            "used",
            "replaced",
            "early",
            "branch",
        ] {
            assert!(
                named_origins.contains(&expected),
                "missing {expected}: {named_origins:?}"
            );
        }
        assert!(
            checked
                .drops()
                .iter()
                .any(|fact| matches!(fact.point(), UnitDropPoint::FunctionEntry(_)))
        );
        assert!(checked.drops().iter().any(|fact| matches!(
            fact.point(),
            UnitDropPoint::CallReturn(_)
        ) && matches!(
            fact.target(),
            UnitDropTarget::Named(_) | UnitDropTarget::Temporary(_)
        )));
        assert!(
            checked
                .drops()
                .iter()
                .any(|fact| matches!(fact.point(), UnitDropPoint::ControlTransfer(_)))
        );
        assert!(
            checked
                .drops()
                .iter()
                .any(|fact| matches!(fact.point(), UnitDropPoint::BranchExit { .. }))
        );
        assert!(
            checked
                .drops()
                .iter()
                .any(|fact| matches!(fact.point(), UnitDropPoint::LoopExit(_))),
            "{:?}",
            checked.drops()
        );
        assert!(
            checked
                .drops()
                .iter()
                .any(|fact| matches!(fact.target(), UnitDropTarget::Temporary(_)))
        );
    }
}

#[test]
fn moved_copyable_and_non_owning_values_never_gain_unique_drop_facts() {
    let text = "class Resource {}\n\
                fun take(own item: Resource): Unit {}\n\
                fun inspect(item: Resource): Unit {}\n\
                fun valid(shared: Resource, inout exclusive: Resource, own owned: Resource, number: Int): Unit {\n\
                    val moved = take(owned)\n\
                    val sharedRead = inspect(shared)\n\
                    val exclusiveRead = inspect(exclusive)\n\
                    val copied = number\n\
                }";
    for rooted in [false, true] {
        let (unit_sources, _, unit) =
            nullable_unit::checked(text, "ownership.ko", rooted, environments());
        assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
        assert!(unit.deferred().is_empty(), "{:?}", unit.deferred());
        let actual = unit
            .drops()
            .iter()
            .map(|fact| unit_sources.slice(fact.value_origin()).unwrap())
            .collect::<Vec<_>>();
        assert!(!actual.contains(&"owned"));
        assert!(!actual.contains(&"shared"));
        assert!(!actual.contains(&"exclusive"));
        assert!(!actual.contains(&"number"));
        assert!(actual.contains(&"item"), "positive owned parameter drop");
        assert!(unit.validate().is_ok(), "complete owned capability");
    }
}

#[test]
fn inout_replacement_and_class_field_mutability_follow_the_closed_rules() {
    for rooted in [false, true] {
        let checked =
            |text: &str| nullable_unit::checked(text, "ownership.ko", rooted, environments());

        let passing = "class Resource {}\n\
                   class Holder(var payload: Resource)\n\
                   value class Inline(var payload: Resource)\n\
                   fun mutate(inout item: Resource): Unit {}\n\
                   fun replace(inout target: Resource, own replacement: Resource): Unit {\n\
                       block { target = replacement }\n\
                       val check = mutate(&target)\n\
                   }\n\
                   fun fields(own holder: Holder, own replacement: Resource): Unit {\n\
                       val changed = mutate(&holder.payload)\n\
                       var inline = Inline(replacement)\n\
                       val inlineChanged = mutate(&inline.payload)\n\
                   }";
        let (_, _, passing_checked) = checked(passing);
        assert!(
            passing_checked.diagnostics().is_empty(),
            "{:?}",
            passing_checked.diagnostics()
        );

        let failing = "class Resource {}\n\
                   class Holder(var payload: Resource)\n\
                   value class Inline(var payload: Resource)\n\
                   fun mutate(inout item: Resource): Unit {}\n\
                   fun borrowed(holder: Holder): Unit { val bad = mutate(&holder.payload) }\n\
                   fun inlineField(own item: Inline): Unit { val bad = mutate(&item.payload) }";
        let (_, _, checked) = checked(failing);
        assert_eq!(codes(checked.diagnostics()), ["L0134", "L0134"]);
    }
}

const SOURCE_WITH_UNKNOWN_INDEX: &str = "class Resource {}\n\
                class Worker { fun inspect(item: Resource): Unit {} }\n\
                fun mutate(inout item: Resource): Unit {}\n\
                fun deferred(own worker: Worker, own list: MutableList<Resource>, own captured: Resource): Unit {\n\
                    val indexed = mutate(&list[0])\n\
                    val unknown = worker[0]\n\
                    val member = worker.inspect(captured)\n\
                    val callback: (own Resource) -> Unit = { input -> val nested = worker.inspect(captured) }\n\
                }";

#[test]
fn valid_intrinsic_index_preserves_member_receiver_and_closure_facts() {
    let text = SOURCE_WITH_UNKNOWN_INDEX.replace("val unknown = worker[0]", "");
    for rooted in [false, true] {
        let (sources, parsed, checked) =
            nullable_unit::checked(&text, "ownership.ko", rooted, environments());
        assert!(
            checked.diagnostics().is_empty(),
            "{:?}",
            checked.diagnostics()
        );
        assert!(checked.deferred().is_empty(), "{:?}", checked.deferred());
        let span_text = |expression: lang_frontend::type_checking::UnitExpressionId| {
            let span = parsed
                .ast()
                .expressions()
                .get(expression.expression())
                .unwrap()
                .span();
            sources.slice(span).unwrap()
        };
        assert_eq!(
            checked
                .loans()
                .iter()
                .filter(|loan| span_text(loan.argument()) == "list[0]")
                .count(),
            1
        );
        let receivers = checked.receiver_facts();
        assert_eq!(receivers.len(), 2);
        assert!(
            receivers
                .iter()
                .all(|fact| span_text(fact.call()) == "worker.inspect(captured)")
        );
        assert_eq!(checked.captures().len(), 2);
        assert!(!checked.drops().is_empty());
        assert!(checked.validate().is_ok());
    }
}

#[test]
fn original_unknown_index_is_rejected_before_unit_ownership() {
    use lang_frontend::type_checking::{FinalTypeAdmissionError, complete_compilation_unit_types};

    // Single inspected incomplete types here. An actual Unit consumer must not
    // proceed to ownership on the same deferred index.
    let text = SOURCE_WITH_UNKNOWN_INDEX;
    let (ne, te) = environments();
    let mut sources = SourceMap::new();
    let source = sources.add_source("ownership.ko", text).unwrap();
    let parsed = parse_file_twice(&sources, source, "original index and receiver source");
    assert!(parsed.diagnostics().is_empty());
    for input in [
        SourceUnitInput::memory_document(source, &parsed),
        SourceUnitInput::new("root", "ownership.ko", source, &parsed),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &ne)
            .unwrap()
            .validate()
            .unwrap();
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &te).unwrap();
        assert!(raw.diagnostics().is_empty(), "{:?}", raw.diagnostics());
        let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) =
            complete_compilation_unit_types(&sources, &inputs, &names, &te, &raw)
        else {
            panic!("non-container subscript must fail Unit final admission");
        };
        let at = text.find("worker[0]").unwrap();
        assert!(
            diagnostics.iter().any(|diagnostic| {
                let span = diagnostic.primary_span();
                diagnostic.code().to_string() == "L0165"
                    && span.source_id() == source
                    && span.start() <= at
                    && span.end() >= at + "worker[0]".len()
            }),
            "the final failure must actually be tied to the unsupported subscript: {diagnostics:?}"
        );
    }
}

#[test]
fn ownership_facts_are_deterministic_across_repeated_checks() {
    let text = "class Resource {}\n\
                fun create(): Resource\n\
                fun inspect(item: Resource): Unit {}\n\
                fun stable(own input: Resource): Unit {\n\
                    val local = create()\n\
                    val first = inspect(input)\n\
                    val second = inspect(local)\n\
                }";
    for rooted in [false, true] {
        let (_, _, first) = nullable_unit::checked(text, "ownership.ko", rooted, environments());
        let (_, _, second) = nullable_unit::checked(text, "ownership.ko", rooted, environments());
        assert!(first.diagnostics().is_empty() && second.diagnostics().is_empty());
        assert!(first.deferred().is_empty() && second.deferred().is_empty());
        assert!(first.clone().validate().is_ok() && second.clone().validate().is_ok());
        assert_eq!(first.loans().len(), 2);
        assert!(first.drops().len() >= 2);

        let bindings = |owned: &lang_frontend::ownership_checking::CompilationUnitOwnership| {
            owned
                .bindings()
                .iter()
                .map(|binding| {
                    (
                        binding.symbol(),
                        binding.kind(),
                        format!("{:?}", binding.declaration_span()),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(bindings(&first), bindings(&second));
        // Span 保留所属 SourceMap 的 owner identity，跨 map 不直接相等；稳定 debug 只暴露
        // 可复现的 map-local SourceId、byte offset 与 AST/symbol identity。
        assert_eq!(
            format!("{:?}", first.loans()),
            format!("{:?}", second.loans())
        );
        assert_eq!(
            format!("{:?}", first.drops()),
            format!("{:?}", second.drops())
        );
        assert_eq!(first.deferred(), second.deferred());
        assert_eq!(
            format!("{:?}", first.diagnostics()),
            format!("{:?}", second.diagnostics())
        );
    }
}

#[test]
fn checked_in_phase3_ownership_fixtures_execute_pass_and_fail_cases() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/phase3");
    for (directory, should_pass) in [("ownership-pass", true), ("ownership-fail", false)] {
        let files = fs::read_dir(root.join(directory))
            .expect("ownership fixture directory")
            .map(|entry| entry.expect("ownership fixture entry").path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "ko"))
            .collect::<Vec<_>>();
        assert_eq!(files.len(), 1, "zero or unexpected {directory} fixtures");
        for path in files {
            let text = fs::read_to_string(&path).expect("UTF-8 ownership fixture");
            let expected = (!should_pass).then(|| {
                fs::read_to_string(path.with_extension("diag")).expect("diagnostic sidecar")
            });
            for rooted in [false, true] {
                let (_, _, unit) =
                    nullable_unit::checked(&text, "ownership.ko", rooted, environments());
                if let Some(expected) = &expected {
                    let actual = unit
                        .diagnostics()
                        .iter()
                        .map(|diagnostic| {
                            let span = diagnostic.primary_span();
                            format!("{}\t{}\t{}", diagnostic.code(), span.start(), span.end())
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                        + "\n";
                    assert_eq!(&actual, expected, "{path:?} (rooted: {rooted})");
                } else {
                    assert!(unit.diagnostics().is_empty(), "{path:?} (rooted: {rooted})");
                }
            }
        }
    }
}

#[test]
fn nullable_when_unselected_condition_does_not_move_first_branch_owner() {
    // A null match skips later conditions, so their owned arguments cannot move this branch's value.
    let text = "class Resource {}
        fun probe(own resource: Resource): Boolean = true
        fun read(resource: Resource): Int = 0
        fun test(flag: Boolean?, own resource: Resource): Int = when (flag) {
            null -> read(resource)
            probe(resource) -> 0
            else -> 0
        }";
    for rooted in [false, true] {
        let (_, _, owned) = nullable_unit::checked(text, "ownership.ko", rooted, environments());
        assert!(
            owned.diagnostics().is_empty(),
            "{rooted}: {:?}",
            owned.diagnostics()
        );
    }
}
