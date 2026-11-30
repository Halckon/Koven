//! 原 nullable adaptation、bare case 与 expected construction 消费者。
use super::super::codes;
use super::checked_entries;
use lang_frontend::type_checking::UnitConstructionTarget;

#[test]
fn nominal_box_and_rc_values_adapt_to_their_nullable_types() {
    let text = "class Node {}\n\
                value class Token(val item: Int)\n\
                fun accepted(): Unit {\n\
                    val node: Node? = Node()\n\
                    val boxed: Box<Token>? = Box(Token(1))\n\
                    val owner: Rc<Int>? = Rc(2)\n\
                }";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 4);
    }
}

#[test]
fn bare_enum_cases_publish_zero_operand_construction_facts() {
    let text = "enum class Flag { On, Off }
                enum class Maybe<T> { Some(item: T), None }
                fun flag(): Flag = Flag.On
                fun none(): Maybe<Int> = Maybe.None";
    let (_, _, entries) = checked_entries(text);
    for (source, names, typed) in entries {
        let [local_names] = names.names().source_units() else {
            panic!("one original source");
        };
        assert_eq!(local_names.source_unit(), source);

        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 2);
        assert_eq!(typed.constructions()[0].arguments(), []);
        assert_eq!(typed.constructions()[1].arguments(), []);
        let UnitConstructionTarget::EnumCase(target) = typed.constructions()[0].target() else {
            panic!("first construction must retain the first source enum case");
        };
        assert_eq!(target.source_unit(), source);
        assert_eq!(
            target.symbol(),
            local_names.resolution().enum_cases()[0].value_symbol()
        );
        assert_eq!(
            typed.constructions()[1].instance().type_arguments().len(),
            1
        );
        assert!(typed.calls().is_empty());
    }
}

#[test]
fn generic_bare_enum_case_requires_an_independent_expected_root() {
    let text = "enum class Maybe<T> { Some(item: T), None }
                fun invalid(): Unit { val result = Maybe.None }";
    let (sources, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0144"]);
        assert_eq!(
            sources
                .slice(typed.diagnostics()[0].primary_span())
                .expect("constructor span"),
            "None"
        );
        assert!(typed.constructions().is_empty());
    }
}

#[test]
fn expected_result_and_intrinsic_box_complete_construction_instances() {
    let text = "class Marker<T> {}
                value class Point(val x: Int)
                fun marker(): Marker<Int> = Marker()
                fun boxed(): Box<Point> = Box(Point(1))
                fun explicit(): Box<Point> = Box<Point>(Point(2))";
    let (_, _, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 5);
        assert!(matches!(
            typed.constructions()[2].target(),
            UnitConstructionTarget::IntrinsicBox
        ));
        assert!(typed.calls().is_empty());
    }
}

#[test]
fn nullable_expected_types_drive_constructors_containers_and_integer_literals_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "enum class Maybe<T> { Some(item: T), None }
                class Marker<T> {}
                fun bareEnum(): Maybe<Int>? = Maybe.None
                fun branchEnum(flag: Boolean): Maybe<Int>? = if (flag) null else Maybe.None
                fun emptyCtor(): Marker<Int>? = Marker()
                fun emptyList(): List<Int>? = listOf()
                fun emptyArray(): Array<Int>? = arrayOf()
                fun contextualBytes(): List<Byte>? = listOf(1)
                fun signedByte(): Byte? = 1
                fun minByte(): Byte? = -128
                fun unsignedByte(): UByte? = 255u";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 3);
        assert_eq!(typed.container_constructions().len(), 3);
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
    assert_eq!(single.constructions().len(), 3);
    assert_eq!(single.container_constructions().len(), 3);
}

#[test]
fn nullable_expected_integer_overflow_still_reports_range_error_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun overflow(): Byte? = 128";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0090"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(codes(single.diagnostics()), ["L0090"]);
}

#[test]
fn expected_type_seeds_generic_constructor_arguments_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "enum class Maybe<T> { Some(item: T), None }
                value class Holder<T>(val item: T)
                fun someList(): Maybe<List<Int>> = Maybe.Some(listOf())
                fun someNull(): Maybe<Int?> = Maybe.Some(null)
                fun someByte(): Maybe<Byte> = Maybe.Some(1)
                fun nullableSomeList(): Maybe<List<Int>?>? = Maybe.Some(listOf())
                fun holderList(): Holder<List<Int>> = Holder(listOf())
                fun holderNull(): Holder<Int?> = Holder(null)
                fun holderByte(): Holder<Byte> = Holder(1)";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 7);
        assert_eq!(typed.container_constructions().len(), 3);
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
    assert_eq!(single.constructions().len(), 7);
    assert_eq!(single.container_constructions().len(), 3);
}

#[test]
fn expected_type_seeded_generic_constructor_rejects_bad_arguments_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "value class Holder<T>(val item: T)
                fun wrongType(): Holder<Int> = Holder(\"hi\")
                fun overflowByte(): Holder<Byte> = Holder(128)";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0084", "L0090"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(codes(single.diagnostics()), ["L0084", "L0090"]);
}

#[test]
fn nested_same_nominal_generics_pass_layout_and_capability_checks_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "enum class Maybe<T> { Some(item: T), None }
                value class Holder<T>(val item: T)
                value class PairOfMaybe(val x: Maybe<Maybe<Int>>)
                value class CopyOnly<T: Copyable>(val item: T)
                value class SendOnly<T: Transferable>(val item: T)
                class Node<T>(val next: Node<T>?, val item: T)
                fun pair(): PairOfMaybe = PairOfMaybe(Maybe.Some(Maybe.None))
                fun copyMaybe(): CopyOnly<Maybe<Maybe<Int>>> = CopyOnly(Maybe.Some(Maybe.Some(1)))
                fun copyHolder(): CopyOnly<Holder<Holder<Int>>> = CopyOnly(Holder(Holder(1)))
                fun sendMaybe(x: SendOnly<Maybe<Maybe<Int>>>): SendOnly<Maybe<Maybe<Int>>> = x
                fun sendNode(x: SendOnly<Node<Node<Int>>>): SendOnly<Node<Node<Int>>> = x";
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
fn nested_same_nominal_generics_still_reject_invalid_bounds_and_cycles_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "enum class Maybe<T> { Some(item: T), None }
                value class Wrap<T>(val item: T)
                value class Bad(val w: Wrap<Wrap<Bad>>)
                value class CopyOnly<T: Copyable>(val item: T)
                class Node<T>(val next: Node<T>?, val item: T)
                fun <T: Transferable> send(x: T) {}
                fun badCopy(x: CopyOnly<Maybe<Maybe<String>>>) {}
                fun badSendMaybe(v: Maybe<Maybe<Rc<Int>>>) { send(v) }
                fun badSendNode(v: Node<Node<Rc<Int>>>) { send(v) }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(
            codes(typed.diagnostics()),
            ["L0116", "L0115", "L0141", "L0141"]
        );
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(
        codes(single.diagnostics()),
        ["L0116", "L0115", "L0141", "L0141"]
    );
}

#[test]
fn expected_type_seeds_intrinsic_box_and_rc_constructions_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "enum class Maybe<T> { Some(item: T), None }
                value class Holder<T>(val item: T)
                fun boxNone(): Box<Maybe<Int>> = Box(Maybe.None)
                fun nullableBoxNone(): Box<Maybe<Int>>? = Box(Maybe.None)
                fun boxHolderByte(): Box<Holder<Byte>> = Box(Holder(1))
                fun rcEmptyList(): Rc<List<Int>> = Rc(listOf())
                fun rcNull(): Rc<Int?> = Rc(null)
                fun rcByte(): Rc<Byte> = Rc(1)
                fun nullableRcByte(): Rc<Byte>? = Rc(1)";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        assert_eq!(typed.constructions().len(), 10);
        assert_eq!(typed.container_constructions().len(), 1);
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
    assert_eq!(single.constructions().len(), 10);
    assert_eq!(single.container_constructions().len(), 1);
}

#[test]
fn expected_type_seeded_intrinsic_rc_rejects_bad_arguments_in_unit_and_single() {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun wrongType(): Rc<Int> = Rc(\"hi\")
                fun overflowByte(): Rc<Byte> = Rc(128)";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0084", "L0090"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(codes(single.diagnostics()), ["L0084", "L0090"]);
}

#[test]
fn diverging_arguments_propagate_completion_through_container_and_intrinsic_constructions_in_unit_and_single()
 {
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "value class Point(val x: Int)
                enum class Maybe<T> { Some(item: T), None }
                fun listDiv(): Int {
                    val xs: List<Int> = listOf(1, return 0)
                }
                fun arrayDiv(): Int {
                    val xs: Array<Int> = Array<Int>(return 0, { i -> i })
                }
                fun forListDiv(): Int {
                    for (item in listOf<Int>(return 1)) { val ignored = item }
                }
                fun nominalDiv(): Int {
                    val p = Point(return 2)
                }
                fun enumDiv(): Int {
                    val m: Maybe<Int> = Maybe.Some(return 3)
                }
                fun boxDiv(): Int {
                    val b: Box<Point> = Box(return 4)
                }
                fun rcDiv(): Int {
                    val r: Rc<Int> = Rc(return 5)
                }
                fun deadBreakInList(): Int {
                    loop {
                        val xs: List<Int> = listOf(return 6, break)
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
fn completing_container_and_intrinsic_constructions_still_report_missing_return_in_unit_and_single()
{
    use lang_frontend::{name_resolution::resolve_names, type_checking::check_types};

    let text = "fun listMissing(): Int {
                    val xs: List<Int> = listOf(1)
                }
                fun rcMissing(): Int {
                    val r: Rc<Int> = Rc(1)
                }";
    let (sources, parsed, entries) = checked_entries(text);
    for (_, _, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0088", "L0088"]);
    }
    let (name_env, type_env) = super::super::environments();
    let resolution = resolve_names(&sources, &parsed, &name_env).expect("single names");
    let single = check_types(&sources, &parsed, &resolution, &type_env).expect("single types");
    assert_eq!(codes(single.diagnostics()), ["L0088", "L0088"]);
}
