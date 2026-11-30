//! 原 enum payload 与 nullable flow 消费者，保留原源码和 smart-cast 事实。
use super::checked_entries;
use lang_frontend::type_checking::{UnitExpressionId, UnitTypeKind};

#[test]
fn type_tests_drive_enum_payload_and_nullable_smart_casts() {
    let text = "enum class Shape { Circle(radius: Int), Point }\n\
                fun radius(shape: Shape): Int {\n\
                    if (shape is Shape.Circle) { return shape.radius }\n\
                    return 0\n\
                }\n\
                fun increment(input: Int?): Int {\n\
                    if (input != null) { return input + 1 }\n\
                    return 0\n\
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (source, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.aggregate_projections().len(), 1);
        let [non_null_use] = typed.non_null_uses() else {
            panic!("expected exactly one proven non-null use");
        };
        assert_eq!(non_null_use.expression().source_unit(), source);
        assert_eq!(non_null_use.symbol().source_unit(), source);
        let expression = parsed
            .ast()
            .expressions()
            .get(non_null_use.expression().expression())
            .expect("non-null expression");
        assert_eq!(sources.slice(expression.span()), Ok("input"));
        assert_eq!(
            typed.types().get(non_null_use.declared_type()),
            Some(&UnitTypeKind::Nullable(non_null_use.narrowed_type()))
        );
        assert_eq!(
            typed.expression_type(non_null_use.expression()),
            Some(non_null_use.narrowed_type())
        );
        assert_eq!(
            typed.non_null_use(non_null_use.expression()),
            Some(*non_null_use)
        );
        let comparison = typed
            .null_comparison(UnitExpressionId::new(
                source,
                parsed
                    .ast()
                    .expressions()
                    .iter()
                    .find(|(_, node)| sources.slice(node.span()) == Ok("input != null"))
                    .expect("null comparison")
                    .0,
            ))
            .expect("typed null comparison fact");
        assert!(comparison.non_null_when_true());
        assert_eq!(comparison.symbol(), non_null_use.symbol());
        assert_eq!(comparison.nullable_type(), non_null_use.declared_type());
    }
}

#[test]
fn exhaustive_when_covers_enum_boolean_nullable_and_short_circuit_facts() {
    let text = "enum class Shape {
                    Circle(radius: Int), Point;
                    fun ownRadius(): Int = when (this) {
                        is Circle -> radius
                        is Point -> 0
                    }
                }
                fun external(shape: Shape): Int = when (shape) {
                    is Shape.Circle -> shape.radius
                    Shape.Point -> 0
                }
                fun positive(shape: Shape): Boolean =
                    shape is Shape.Circle && shape.radius > 0
                fun local(shape: Shape): Boolean {
                    val current = shape
                    return current is Shape.Circle && current.radius > 0
                }
                fun disjunction(shape: Shape): Boolean =
                    shape !is Shape.Circle || shape.radius > 0
                fun afterExit(shape: Shape): Int {
                    if (shape !is Shape.Circle) { return 0 }
                    return shape.radius
                }
                fun nullable(shape: Shape?): Int = when (shape) {
                    null -> 0
                    is Shape.Circle -> shape.radius
                    is Shape.Point -> 0
                }
                fun boolean(flag: Boolean): Int = when (flag) {
                    true -> 1
                    false -> 0
                }
                fun preserveRoot(shape: Shape): Shape {
                    if (shape is Shape.Circle) { return shape }
                    return shape
                }";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn generic_enum_case_tests_substitute_root_arguments_for_payloads() {
    let text = "enum class Maybe<T> {
                    Some(item: T), None;
                    fun valueOr(fallback: T): T = when (this) {
                        is Some -> item
                        is None -> fallback
                    }
                }
                fun external(input: Maybe<Int>): Int = when (input) {
                    is Maybe.Some<Int> -> input.item
                    is Maybe.None<Int> -> 0
                }";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

#[test]
fn nullable_enum_monotonic_narrowing_and_null_comparisons_pass_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "enum class Maybe<T> { Some(item: T), None }
                fun andNonNullThenIs(m: Maybe<Int>?): Int {
                    if (m != null && m is Maybe.Some<Int>) { return m.item }
                    return 0
                }
                fun nestedNonNullThenIs(m: Maybe<Int>?): Int {
                    if (m != null) { if (m is Maybe.Some<Int>) { return m.item } }
                    return 0
                }
                fun orNullOrNotIs(m: Maybe<Int>?): Int {
                    if (m == null || m !is Maybe.Some<Int>) { return 0 }
                    return m.item
                }
                fun whileNonNullAndIs(m: Maybe<Int>?): Int {
                    while (m != null && m is Maybe.Some<Int>) { return m.item }
                    return 0
                }
                fun chainedPayloadGuard(m: Maybe<Int>?): Int {
                    if (m != null && m is Maybe.Some<Int> && m.item > 0) { return m.item }
                    return 0
                }
                fun isThenAndNonNull(m: Maybe<Int>?): Int {
                    if (m is Maybe.Some<Int> && m != null) { return m.item }
                    return 0
                }
                fun nestedIsThenNonNull(m: Maybe<Int>?): Int {
                    if (m is Maybe.Some<Int>) { if (m != null) { return m.item } }
                    return 0
                }
                fun whenIsThenNonNull(m: Maybe<Int>?): Int = when (m) {
                    is Maybe.Some<Int> -> {
                        if (m != null) { return m.item }
                        0
                    }
                    else -> 0
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
}

#[test]
fn conflicting_enum_case_narrowings_clear_payload_access_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "enum class Maybe<T> { Some(item: T), None }
                fun impossible(m: Maybe<Int>?): Int {
                    if (m != null && m is Maybe.Some<Int> && m is Maybe.None<Int>) { return m.item }
                    return 0
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(
            typed
                .diagnostics()
                .iter()
                .map(|diagnostic| diagnostic.code().to_string())
                .collect::<Vec<_>>(),
            ["L0113"]
        );
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(
        single
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>(),
        ["L0113"]
    );
}

#[test]
fn cross_package_nullable_enum_monotonic_narrowing_passes_in_unit() {
    use lang_frontend::{
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
        },
        source::SourceMap,
        type_checking::check_compilation_unit_types,
    };

    let mut sources = SourceMap::new();
    let lib_id = sources
        .add_source(
            "src/lib/models.ko",
            "package lib\npublic enum class Maybe<T> { Some(item: T), None }\n",
        )
        .expect("add lib");
    let app_id = sources
        .add_source(
            "src/app/main.ko",
            "package app\n\
             fun a(m: lib.Maybe<Int>?): Int { if (m != null && m is lib.Maybe.Some) { return m.item }; return 0 }\n\
             fun b(m: lib.Maybe<Int>?): Int { if (m is lib.Maybe.Some && m != null) { return m.item }; return 0 }\n",
        )
        .expect("add app");
    let lib_file = super::super::parse_file_twice(&sources, lib_id, "lib");
    let app_file = super::super::parse_file_twice(&sources, app_id, "app");
    let inputs = [
        SourceUnitInput::new("root", "lib/models.ko", lib_id, &lib_file),
        SourceUnitInput::new("root", "app/main.ko", app_id, &app_file),
    ];
    let (name_env, type_env) = super::super::environments();
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
        .expect("names")
        .validate()
        .expect("valid names");
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_env).expect("typed");
    assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    assert!(typed.validate().is_ok());
}

#[test]
fn elvis_diverging_fallback_narrows_stable_left_operand_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun fail(): Nothing = fail()
                fun earlyReturn(x: Int?): Int {
                    val y = x ?: return 0
                    return x + y
                }
                fun groupedReturn(x: Int?): Int {
                    val y = (x) ?: return 0
                    return x + y
                }
                fun nothingCallFallback(x: Int?): Int {
                    val y = x ?: fail()
                    return x + y
                }
                fun bothNarrow(x: Int?): Int {
                    val y = x ?: if (x == null) { return 0 } else { 1 }
                    return x + y
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
}

#[test]
fn elvis_completing_fallback_or_reassignment_does_not_narrow_left_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun completingFallback(x: Int?): Int {
                    val y = x ?: 0
                    return x
                }
                fun reassignedAfterElvis(input: Int?): Int {
                    var x = input
                    val y = x ?: return 0
                    x = null
                    return x
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(crate::codes(typed.diagnostics()), ["L0084", "L0084"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(crate::codes(single.diagnostics()), ["L0084", "L0084"]);
}

#[test]
fn ordinary_loop_and_diverging_condition_completion_match_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun spinNothing(): Nothing { loop {} }
                fun spinContinue(): Int { loop { continue } }
                fun deadBreakAfterReturn(): Int {
                    loop {
                        return 1
                        break
                    }
                }
                fun divergingIfCondition(): Int {
                    if (return 1) { val ignored = 0 }
                }
                fun divergingWhileCondition(): Int {
                    while (return 1) { break }
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
}

#[test]
fn ordinary_loop_with_reachable_break_or_while_true_reports_missing_return_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun loopWithBreak(flag: Boolean): Int {
                    loop {
                        if (flag) { break }
                        return 1
                    }
                }
                fun whileTrueDoesNotFold(): Int {
                    while (true) {}
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(crate::codes(typed.diagnostics()), ["L0088", "L0088"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(crate::codes(single.diagnostics()), ["L0088", "L0088"]);
}

#[test]
fn diverging_call_operands_and_type_test_propagate_completion_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "class Node { fun read(): Int = 1 }
                enum class Shape { Circle(radius: Int), Point }
                fun makeList(x: Int): List<Int> = listOf(x)
                fun makeNode(x: Int): Node = Node()
                fun makeFn(x: Int): (Int) -> Int = { y -> y }
                fun sink(a: Int, b: Int): Int = a + b
                fun divergingCallArg(): Int {
                    val v = sink(1, return 0)
                }
                fun divergingForCallSource(): Int {
                    for (item in makeList(return 1)) { val ignored = item }
                }
                fun divergingReceiver(): Int {
                    val v = makeNode(return 2).read()
                }
                fun divergingCallee(): Int {
                    val v = makeFn(return 3)(1)
                }
                fun deadBreakInCall(): Int {
                    loop {
                        val v = sink(return 4, break)
                    }
                }
                fun makeShape(x: Int): Shape = Shape.Point
                fun divergingTypeTest(): Int {
                    if (makeShape(return 5) is Shape.Circle) { val ignored = 0 }
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
}

#[test]
fn completing_call_still_reports_missing_return_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun sink(a: Int): Int = a
                fun missing(): Int {
                    val v = sink(1)
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(crate::codes(typed.diagnostics()), ["L0088"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(crate::codes(single.diagnostics()), ["L0088"]);
}

#[test]
fn when_diverging_subject_selector_and_unreachable_else_match_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun pred(x: Int): Boolean = x > 0
                fun divergingSubject(): Int {
                    when (return 1) {
                        else -> 2
                    }
                }
                fun deadBreakUnderDivergingSubject(): Int {
                    loop {
                        when (return 1) {
                            else -> break
                        }
                    }
                }
                fun unreachableElseAfterBoolean(flag: Boolean): Int {
                    when (flag) {
                        true -> return 1
                        false -> return 2
                        else -> 3
                    }
                }
                fun divergingSelectorStopsMiss(flag: Boolean): Int {
                    when (flag) {
                        true, pred(return 7) -> return 2
                    }
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
}

#[test]
fn when_with_reachable_completing_branch_still_reports_missing_return_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun completingArm(flag: Boolean): Int {
                    when (flag) {
                        true -> return 1
                        false -> 2
                    }
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(crate::codes(typed.diagnostics()), ["L0088"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(crate::codes(single.diagnostics()), ["L0088"]);
}

#[test]
fn string_interpolation_destructuring_and_container_assignment_propagate_completion_in_unit_and_single()
 {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "value class Pair(val first: Int, val second: Int)
                fun id(x: Int): Int = x
                fun makePair(x: Int): Pair = Pair(x, x)
                fun divergingInterpolation(): Int {
                    val s = \"head-${return 1}-tail\"
                }
                fun deadBreakInInterpolation(): Int {
                    loop {
                        val s = \"${return 1}-${break}\"
                    }
                }
                fun deadBreakInBinary(): Int {
                    loop {
                        val n = id(return 1) + id(break)
                    }
                }
                fun divergingDestructuring(): Int {
                    val (first, second) = makePair(return 2)
                }
                fun divergingIndexAssignment(arr: Array<Int>): Int {
                    arr[return 3] = 4
                }
                fun deadBreakInIndexAssignment(arr: Array<Int>): Int {
                    loop {
                        arr[return 3] = break
                    }
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
}

#[test]
fn completing_interpolation_and_destructuring_still_report_missing_return_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "value class Pair(val first: Int, val second: Int)
                fun missingAfterInterpolation(x: Int): Int {
                    val s = \"value=${x}\"
                }
                fun missingAfterDestructuring(p: Pair): Int {
                    val (first, second) = p
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(crate::codes(typed.diagnostics()), ["L0088", "L0088"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(crate::codes(single.diagnostics()), ["L0088", "L0088"]);
}

fn map_environments() -> (
    lang_frontend::name_resolution::NameEnvironment,
    lang_frontend::type_checking::TypeEnvironment,
) {
    use lang_frontend::{
        name_resolution::NameEnvironment,
        type_checking::{
            BuiltinType, Capability, IntrinsicCallable, IntrinsicTypeConstructor, TypeEnvironment,
        },
    };
    let mut names = NameEnvironment::new();
    let builtins = [
        BuiltinType::Int,
        BuiltinType::Boolean,
        BuiltinType::Unit,
        BuiltinType::Nothing,
    ]
    .map(|builtin| {
        (
            names.declare_type(builtin.name()).expect("builtin"),
            builtin,
        )
    });
    let hashable = names.declare_type("Hashable").expect("Hashable");
    let intrinsics = [
        (
            names.declare_type("MutableList").expect("MutableList"),
            IntrinsicTypeConstructor::MutableList,
        ),
        (
            names.declare_type("Map").expect("Map"),
            IntrinsicTypeConstructor::Map,
        ),
        (
            names.declare_type("MutableMap").expect("MutableMap"),
            IntrinsicTypeConstructor::MutableMap,
        ),
    ];
    let callables = [
        (
            names
                .declare_function("mutableListOf")
                .expect("mutableListOf"),
            IntrinsicCallable::MutableListOf,
        ),
        (
            names.declare_function("mapOf").expect("mapOf"),
            IntrinsicCallable::MapOf,
        ),
        (
            names
                .declare_function("mutableMapOf")
                .expect("mutableMapOf"),
            IntrinsicCallable::MutableMapOf,
        ),
    ];
    let mut types = TypeEnvironment::new(&names);
    for (symbol, builtin) in builtins {
        types.bind_builtin(symbol, builtin).expect("builtin");
    }
    types
        .bind_capability(hashable, Capability::Hashable)
        .expect("Hashable");
    for (symbol, intrinsic) in intrinsics {
        types.bind_intrinsic(symbol, intrinsic).expect("intrinsic");
    }
    for (symbol, callable) in callables {
        types
            .bind_intrinsic_callable(symbol, callable)
            .expect("callable");
    }
    (names, types)
}

#[test]
fn map_and_mutable_list_methods_isolate_dead_breaks_after_diverging_operands_in_unit_and_single() {
    use lang_frontend::{
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names, resolve_names,
        },
        source::SourceMap,
        type_checking::{check_compilation_unit_types, check_types},
    };

    let text = "fun makeMap(x: Int): MutableMap<Int, Int> = mutableMapOf<Int, Int>()
                fun makeList(x: Int): MutableList<Int> = mutableListOf<Int>()
                fun deadBreakInMapPut(m: MutableMap<Int, Int>): Int {
                    loop {
                        m.put(return 1, break)
                    }
                }
                fun deadBreakInMapIndexAssign(m: MutableMap<Int, Int>): Int {
                    loop {
                        m[return 2] = break
                    }
                }
                fun deadBreakInMapReceiverIndex(): Int {
                    loop {
                        val v = makeMap(return 3)[break]
                    }
                }
                fun deadBreakInMapReceiverGet(): Int {
                    loop {
                        val v = makeMap(return 4).get(break)
                    }
                }
                fun deadBreakInListInsertAt(xs: MutableList<Int>): Int {
                    loop {
                        xs.insertAt(return 5, break)
                    }
                }
                fun deadBreakInListReceiverAdd(): Int {
                    loop {
                        makeList(return 6).add(break)
                    }
                }";
    let mut sources = SourceMap::new();
    let source = sources.add_source("flow_map.ko", text).expect("source");
    let parsed = super::super::parse_file_twice(&sources, source, "flow_map");
    let (name_env, type_env) = map_environments();
    let inputs = [SourceUnitInput::memory_document(source, &parsed)];
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let unit_names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
        .expect("unit names")
        .validate()
        .expect("valid unit names");
    let unit_typed =
        check_compilation_unit_types(&sources, &inputs, &unit_names, &type_env).expect("unit");
    assert!(
        unit_typed.diagnostics().is_empty(),
        "{:?}",
        unit_typed.diagnostics()
    );
    assert!(unit_typed.validate().is_ok());

    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
}

#[test]
fn map_and_mutable_list_with_reachable_break_still_report_missing_return_in_unit_and_single() {
    use lang_frontend::{
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names, resolve_names,
        },
        source::SourceMap,
        type_checking::{check_compilation_unit_types, check_types},
    };

    let text = "fun reachableBreakInMapPut(m: MutableMap<Int, Int>): Int {
                    loop {
                        m.put(1, break)
                    }
                }
                fun reachableBreakInListInsertAt(xs: MutableList<Int>): Int {
                    loop {
                        xs.insertAt(0, break)
                    }
                }";
    let mut sources = SourceMap::new();
    let source = sources.add_source("flow_map_neg.ko", text).expect("source");
    let parsed = super::super::parse_file_twice(&sources, source, "flow_map_neg");
    let (name_env, type_env) = map_environments();
    let inputs = [SourceUnitInput::memory_document(source, &parsed)];
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let unit_names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
        .expect("unit names")
        .validate()
        .expect("valid unit names");
    let unit_typed =
        check_compilation_unit_types(&sources, &inputs, &unit_names, &type_env).expect("unit");
    assert_eq!(crate::codes(unit_typed.diagnostics()), ["L0088", "L0088"]);

    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(crate::codes(single.diagnostics()), ["L0088", "L0088"]);
}

#[test]
fn pr515_when_alternatives_overload_preselection_and_boolean_edges_match_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun id(x: Int): Int = x
                fun pred(x: Int): Boolean = x > 0
                fun sink(a: Int, b: Int): Int = a + b
                fun sink(a: Int, b: String): Int = a
                fun <T> wrap(tag: T, a: Int, b: Int): Int = a
                fun whenDivergingAlt(flag: Boolean): Int {
                    when (flag) {
                        pred(return 7), true -> 3
                    }
                }
                fun overloadDeadBreak(): Int {
                    loop {
                        val x = sink(return 1, id(break))
                    }
                }
                fun genericDeadBreak(): Int {
                    loop {
                        val x = wrap(1, return 1, id(break))
                    }
                }
                fun ifAndDeadBreak(flag: Boolean): Int {
                    loop {
                        if (flag && ((return 7) == 0)) { break }
                    }
                }
                fun whileOrDeadBreak(flag: Boolean): Int {
                    loop {
                        while (flag || ((return 7) == 0)) {}
                        break
                    }
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
}

#[test]
fn pr515_reachable_else_or_while_break_still_reports_missing_return_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun ifAndReachableElseBreak(flag: Boolean): Int {
                    loop {
                        if (flag && ((return 7) == 0)) { 0 } else { break }
                    }
                }
                fun whileOrReachableBodyBreak(flag: Boolean): Int {
                    loop {
                        while (flag || ((return 7) == 0)) { break }
                        break
                    }
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(crate::codes(typed.diagnostics()), ["L0088", "L0088"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(crate::codes(single.diagnostics()), ["L0088", "L0088"]);
}

#[test]
fn pr515_box_rc_empty_branch_reports_mismatch_without_panicking_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "value class Boxed(val v: Int)
                fun boxEmptyIf(flag: Boolean): Box<Boxed> =
                    Box(if (flag) {} else { Boxed(1) })
                fun rcEmptyIf(flag: Boolean): Rc<Int> =
                    Rc(if (flag) {} else { 1 })";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(crate::codes(typed.diagnostics()), ["L0084", "L0084"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(crate::codes(single.diagnostics()), ["L0084", "L0084"]);
}

#[test]
fn pr515_generic_construction_nested_short_circuit_when_boolean_and_if_narrowing_match() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "class P<T>(val tag: T, val a: Int, val b: Int)
                fun id(x: Int): Int = x
                fun pred(x: Int): Boolean = x > 0
                fun genericConstructionDeadBreak(): Int {
                    loop {
                        val p = P(1, return 1, id(break))
                    }
                }
                fun nestedShortCircuitAndDeadBreak(flag: Boolean): Int {
                    loop {
                        val b = (flag && pred(return 1)) && pred(break)
                    }
                }
                fun nestedShortCircuitOrDeadBreak(flag: Boolean): Int {
                    loop {
                        val b = (flag || pred(return 1)) || pred(break)
                    }
                }
                fun whenBooleanSubjectDeadBreak(flag: Boolean): Int {
                    loop {
                        when (flag && pred(return 1)) {
                            true -> break
                            false -> return 2
                        }
                    }
                }
                fun unreachableIfAssignKeepsNarrowing(input: Int?, flag: Boolean): Int {
                    var x = input
                    val y = x ?: return 0
                    if (flag && pred(return 1)) {
                        x = null
                    }
                    return x
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert!(typed.validate().is_ok());
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    assert!(
        resolution.diagnostics().is_empty(),
        "{:?}",
        resolution.diagnostics()
    );
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert!(
        single.diagnostics().is_empty(),
        "{:?}",
        single.diagnostics()
    );
}

#[test]
fn pr515_unit_container_pending_exits_do_not_record_dead_break_in_loop_recovery() {
    use lang_frontend::{
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
        },
        source::SourceMap,
        type_checking::check_compilation_unit_types,
    };

    let text = "fun mapPendingDeadBreak(m: MutableMap<Int, Int>): Int {
                    loop {
                        val v = (if (true) { return 1 } else { m }).get(break)
                    }
                }
                fun listPendingDeadBreak(xs: MutableList<Int>): Int {
                    loop {
                        (if (true) { return 1 } else { xs }).add(break)
                    }
                }
                fun listConstructionPendingDeadBreak(): Int {
                    loop {
                        val ys = mutableListOf(if (true) { return 1 } else { 0 }, break)
                    }
                }";
    let mut sources = SourceMap::new();
    let source = sources
        .add_source("flow_pending_container.ko", text)
        .expect("source");
    let parsed = super::super::parse_file_twice(&sources, source, "flow_pending_container");
    let (name_env, type_env) = map_environments();
    let inputs = [SourceUnitInput::memory_document(source, &parsed)];
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let unit_names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
        .expect("unit names")
        .validate()
        .expect("valid unit names");
    let unit_typed =
        check_compilation_unit_types(&sources, &inputs, &unit_names, &type_env).expect("unit");
    assert_eq!(
        crate::codes(unit_typed.diagnostics()),
        ["L0088", "L0088", "L0088"]
    );
}
