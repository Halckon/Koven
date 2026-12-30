//! SPEC-0455: existing whole-root nullable view/take must use normal refinement.
use super::route;
use crate::{llvm::render_verified_program, ssa::verify::verify_program};

#[path = "owned_nullable_root_identity.rs"]
mod owned_nullable_root_identity;

#[test]
fn nullable_string_when_compares_the_shared_parameter_without_taking_it() {
    use crate::ssa::model::{EntityId, Operation};

    for key in ["key", "((key))"] {
        let source = format!(
            "fun f(x: String?, key: String): Int = when (x) {{ {key} -> 1; null -> 2; else -> 0 }}"
        );
        let (lowered, refined) = route(&source);
        let program = lowered.expect("a shared selector can be observed directly");
        assert!(
            refined,
            "the normal nullable string route should handle {key}"
        );
        verify_program(&program).unwrap();
        render_verified_program(&program).unwrap();
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let entry = f.block(f.entry_block().unwrap()).unwrap();
        let [left @ EntityId::Loan(_), right @ EntityId::Loan(_)] = entry.parameters.as_slice()
        else {
            panic!("both operands must be caller loans")
        };
        assert_eq!(
            f.instruction(entry.instructions[0]).unwrap().operation,
            Operation::StringEqual {
                left: *left,
                right: *right,
            }
        );
        assert!(!f.instructions.iter().any(|row| matches!(
            row.operation,
            Operation::Drop { .. } | Operation::StringClone { .. } | Operation::BorrowEnd { .. }
        )));
    }
}

#[test]
fn nullable_string_when_reborrows_inout_selector() {
    use crate::ssa::model::Operation;

    let source =
        "fun f(x: String?, inout key: String): Int = when (x) { key -> 1; null -> 2; else -> 0 }";
    let (lowered, refined) = route(source);
    let program = lowered.expect("an inout selector can be reborrowed as a shared loan");
    assert!(
        refined,
        "the normal nullable string route should handle inout key"
    );
    verify_program(&program).unwrap();
    render_verified_program(&program).unwrap();
    let f = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    assert!(
        f.instructions
            .iter()
            .any(|row| matches!(row.operation, Operation::StringEqual { .. }))
    );
}

#[test]
fn nullable_string_when_still_rejects_computed_and_non_shared_selectors() {
    for (parameter, key) in [("own key: String", "key"), ("key: String?", "key")] {
        let source = format!(
            "fun f(x: String?, {parameter}): Int = when (x) {{ {key} -> 1; null -> 2; else -> 0 }}"
        );
        let (lowered, _) = route(&source);
        assert_eq!(
            lowered.err().expect("unsupported candidate").kind,
            crate::ssa::LoweringErrorKind::UnsupportedNode,
            "{source}"
        );
    }
}

#[test]
fn nullable_string_multi_arm_when_lends_only_the_non_null_else_edge() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::model::{EntityId, Operation, TerminatorKind},
    };
    use lang_frontend::{name_resolution::SymbolKind, ownership_checking::UnitLoanTarget};

    for (declaration, expected) in [
        (
            r#"fun f(x: String?): Int =
    when ((x)) { (null), "a" -> 0; "b" -> 2; else -> take((x)) }"#,
            "borrowed",
        ),
        (
            r#"fun f(x: String?, key: String): Int =
    when ((x)) { (null), ((key)) -> 0; "b" -> 2; else -> take((x)) }"#,
            "borrowed",
        ),
        (
            r#"fun f(): Int {
    val x: String? = "value"
    when (x) { "a", null -> return 0; "b" -> return 2; else -> return take(x) }
}"#,
            "owned",
        ),
    ] {
        let text = format!("fun take(s: String): Int = 1\n{declaration}");
        let unit = UnitSource::analyze("string-when.ko", &text).unwrap();
        unit.assert_frontend_clean();
        // Multi-arm matches supply a narrowed argument and its normal shared loan,
        // independently of the specialized null/else descriptor.
        assert!(unit.types().nullable_whens().is_empty());
        let [loan] = unit.ownership().loans() else {
            panic!("one shared argument");
        };
        let fact = unit.types().non_null_use(loan.argument()).unwrap();
        assert!(matches!(loan.target(), UnitLoanTarget::Place(place)
            if place.is_root() && place.root() == fact.symbol()));
        let (program, entry) = unit
            .lower_entry(unit.declaration("f", SymbolKind::Function))
            .expect("the null miss carries a shared view to else");
        verify_program(&program).unwrap();
        render_verified_program(&program).unwrap();
        let f = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let proofs: Vec<_> = f
            .blocks
            .iter()
            .filter_map(|block| match block.terminator.as_ref()?.kind {
                TerminatorKind::NullableBranch { .. } => Some("owned"),
                TerminatorKind::NullableLoanBranch { .. } => Some("borrowed"),
                _ => None,
            })
            .collect();
        assert_eq!(proofs, [expected]);
        assert!(
            !f.instructions
                .iter()
                .any(|i| matches!(i.operation, Operation::NullableTake { .. }))
        );
        let mut instructions = f.instructions.iter();
        let view = instructions
            .find_map(|i| {
                let Operation::DirectCall { arguments, .. } = &i.operation else {
                    return None;
                };
                let [EntityId::Loan(loan)] = arguments.as_slice() else {
                    panic!("shared view")
                };
                Some(*loan)
            })
            .expect("the else arm calls take");
        assert!(
            instructions.any(|i| matches!(i.operation,
            Operation::BorrowEnd { loan } if loan == view)),
            "the view ends after the call, before joining or returning"
        );
    }
}

#[test]
fn nullable_string_multi_arm_when_does_not_lend_a_replacement_early() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource, ssa::model::TerminatorKind,
    };
    use lang_frontend::name_resolution::SymbolKind;

    for (prefix, expected) in [("", 1), ("read(x); read(x);", 2)] {
        let text = format!(
            r#"fun read(s: String) {{}}
fun pick(k: Int): String? = if (k == 0) null else "item"
fun f(k: Int) {{
    var x = pick(k)
    when (x) {{
        null -> {{}}
        "a" -> {{}}
        else -> {{ {prefix} x = pick(k + 1); if (x == null) return; read(x) }}
    }}
}}"#
        );
        let unit = UnitSource::analyze("string-write.ko", &text).unwrap();
        unit.assert_frontend_clean();
        let (program, entry) = unit
            .lower_entry(unit.declaration("f", SymbolKind::Function))
            .expect("the replacement uses the if proof");
        verify_program(&program).unwrap();
        render_verified_program(&program).unwrap();
        let f = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let proofs = f
            .blocks
            .iter()
            .filter(|block| {
                matches!(
                    block.terminator.as_ref().map(|term| &term.kind),
                    Some(
                        TerminatorKind::NullableBranch { .. }
                            | TerminatorKind::NullableLoanBranch { .. }
                    )
                )
            })
            .count();
        assert_eq!(proofs, expected, "only pre-write reads need a when view");
    }
}

#[test]
fn nullable_string_multi_arm_when_borrow_does_not_authorize_a_move() {
    let source = r#"fun read(x: String): Unit {}
fun consume(own x: String): Int = 1
fun f(own x: String?): Int =
    when (x) { null -> 0; "a" -> 1; else -> { read(x); consume(x) } }"#;
    let (lowered, _) = route(source);
    assert_eq!(
        lowered
            .err()
            .expect("a shared use must not enable a later take")
            .kind,
        crate::ssa::LoweringErrorKind::UnsupportedNode
    );
}

#[test]
fn owned_pointer_nullable_when_views_and_takes_refine_through_the_normal_unit_entry() {
    for (family, declarations, inner) in [
        ("class", "class Node {}", "Node"),
        ("Box", "value class Cell(val value: Int)", "Box<Cell>"),
        ("Rc", "", "Rc<Int>"),
    ] {
        for (mode, parameter, exits) in [
            ("view", "", false),
            ("take", "own ", false),
            ("take-then-return", "own ", true),
        ] {
            let (formal, argument, continuation) = if exits {
                (", own result: Int", ", return", "\nprintln(\"after\")")
            } else {
                ("", "", "")
            };
            let source = format!(
                "{declarations}\n\
                 fun accept({parameter}value: {inner}{formal}): Unit {{}}\n\
                 fun f(own subject: {inner}?): Unit {{\n\
                   when (subject) {{ null -> {{}}; else -> {{ accept((subject){argument}) }} }}{continuation}\n\
                 }}"
            );
            let (lowered, refined) = route(&source);
            let program = lowered.unwrap_or_else(|error| {
                panic!("existing {family} {mode} capability must remain successful: {error:?}")
            });
            verify_program(&program).expect("normal Unit SSA and ownership verify");
            render_verified_program(&program).expect("normal Unit LLVM verifies");
            assert!(
                refined,
                "SPEC-0455: existing {family} {mode} must refine, not just lower successfully"
            );
        }
    }
}

#[test]
fn all_frozen_owned_nullable_when_functions_refine_from_their_original_entry() {
    let common = [
        "repeated",
        "later",
        "earlyReturn",
        "earlyBreak",
        "earlyContinue",
        "temporary",
    ];
    for (family, source) in [
        (
            "Node",
            include_str!("../../native_nullable_when_tests/sources/node.ko"),
        ),
        (
            "Box",
            include_str!("../../native_nullable_when_tests/sources/box.ko"),
        ),
        (
            "Rc",
            include_str!("../../native_nullable_when_tests/sources/rc.ko"),
        ),
    ] {
        let (result, routed) = super::routing::routes_from_entry(source, "entry");
        let program =
            result.unwrap_or_else(|error| panic!("{family}: original Unit failed: {error:?}"));
        verify_program(&program).expect("complete original Unit SSA/ownership");
        render_verified_program(&program).expect("complete original Unit LLVM");
        let mut expected = common.to_vec();
        if family == "Node" {
            expected.extend([
                "temporaryReturn",
                "temporaryBreak",
                "temporaryContinue",
                "doubleReturn",
                "temporaryDoubleReturn",
                "takenReturn",
            ]);
        }
        for function in expected {
            let prefix = format!("koven.p.{function}.d");
            assert!(
                routed.iter().any(|route| route.starts_with(&prefix)),
                "{family}.{function}: the original successful body must refine; routes={routed:?}"
            );
        }
    }
}

#[test]
fn complete_nullable_when_documents_keep_single_and_project_layouts() {
    for source in [
        include_str!("../../native_nullable_when_tests/sources/node.ko"),
        include_str!("../../native_nullable_when_tests/sources/box.ko"),
        include_str!("../../native_nullable_when_tests/sources/rc.ko"),
    ] {
        let outcomes =
            super::super::integer_range_value_tests::collect_sources(&[source.to_owned()]);
        assert_eq!(
            outcomes.len(),
            2,
            "both real single/project layouts execute"
        );
        for (layout, outcome) in outcomes.into_iter().enumerate() {
            let program = outcome.unwrap_or_else(|error| panic!("layout {layout}: {error}"));
            verify_program(&program).expect("layout ownership/SSA verifies");
            render_verified_program(&program).expect("layout LLVM verifies");
        }
    }
}

#[test]
fn nullable_when_input_order_and_uncalled_sibling_keep_the_reached_product() {
    let source = r#"class Node {}
fun observe(value: Node): Unit {}
fun scan(own subject: Node?): Unit {
    when (subject) { null -> {}; else -> { observe((subject)) } }
}
fun entry(): Unit { val subject: Node? = Node(); scan(subject) }
"#;
    let lower = |sibling: &str, reverse| {
        let (result, mut routes) = super::routing::routes_with_sibling(source, sibling, reverse);
        let program = result.expect("the original reached nullable When still lowers");
        verify_program(&program).expect("project ownership/SSA verifies");
        let llvm = render_verified_program(&program).expect("project LLVM verifies");
        routes.sort();
        assert!(routes.iter().any(|name| name.starts_with("koven.p.scan.d")));
        (super::render_program(&program), llvm, routes)
    };
    let control = "fun unused(): Unit {}";
    let forward = lower(control, false);
    assert_eq!(
        forward,
        lower(control, true),
        "same-source reverse input: exact SSA/LLVM/routes"
    );
    for sibling in [
        "fun unused(): Unit { val text: String = \"unreached\" }",
        "fun unused(): Unit { val wide: Long = 1 }",
    ] {
        assert_eq!(
            forward,
            lower(sibling, false),
            "uncalled local types must not pollute reached products"
        );
    }
}

#[test]
fn copyable_char_value_class_and_enum_nullable_when_route_through_refine() {
    for source in [
        r#"
fun f(c: Char?): Int = when (c) {
    null -> -1
    else -> if (c == 'a') { 1 } else { 2 }
}
"#,
        r#"
value class Point(val x: Int, val y: Int)
fun f(p: Point?): Int = when (p) {
    null -> -1
    else -> p.x + p.y
}
"#,
        r#"
enum class Code { Empty, Value(v: Int) }
fun f(c: Code?): Int = when (c) {
    null -> -1
    else -> when (c) {
        is Code.Empty -> 0
        is Code.Value -> c.v
    }
}
"#,
    ] {
        let (result, routed) =
            crate::ssa::refine_subset_tests::routing::routes_from_entry(source, "f");
        assert!(
            routed.iter().any(|name| name.starts_with("koven.p.f.d")),
            "expected Refine route for:
{source}"
        );
        if let Err(err) = result {
            panic!(
                "expected SSA lowering for:
{source}: {err:?}"
            );
        }
    }
}

#[test]
fn copyable_value_class_parameter_safe_member_routes_through_refine() {
    for source in [
        r#"
value class Point(val x: Int, val y: Int)
fun f(p: Point?): Int? = p?.x
"#,
        r#"
value class Point(val x: Int, val y: Int)
fun f(own p: Point?): Int? = p?.x
"#,
        r#"
value class Point(val x: Int, val y: Int)
fun f(inout p: Point?): Int? = p?.x
"#,
        r#"
value class Point(val x: Int, val y: Int)
value class Outer(val inner: Point?)
fun f(o: Outer?): Int? = o?.inner?.x
"#,
        r#"
value class Point(val x: Int, val y: Int)
fun f(p: Point?): Int = p?.x ?: -1
"#,
        r#"
value class Point(val x: Int, val y: Int)
fun f(inout p: Point): Int? = p?.x
"#,
        r#"
value class Point(val x: Int, val y: Int)
fun f(inout p: Point?): Int {
    val first = p?.x ?: -3
    p = Point(first + 10, 0)
    return p?.x ?: -4
}
"#,
        r#"
value class Point(val x: Int, val y: Int)
fun f(inout p: Point): Int = p?.y ?: -6
"#,
    ] {
        let (result, routed) =
            crate::ssa::refine_subset_tests::routing::routes_from_entry(source, "f");
        assert!(
            routed.iter().any(|name| name.starts_with("koven.p.f.d")),
            "expected Refine route for:
{source}"
        );
        if let Err(err) = result {
            panic!(
                "expected SSA lowering for:
{source}: {err:?}"
            );
        }
    }
}

#[test]
fn constructor_null_literal_arguments_route_through_refine() {
    for source in [
        r#"
value class Point(val x: Int, val y: Int)
value class Outer(val inner: Point?)
fun f(): Int {
    val o = Outer(null)
    return o.inner?.x ?: -1
}
"#,
        r#"
value class Point(val x: Int, val y: Int)
class Holder(val inner: Point?)
fun f(): Int {
    val h = Holder(null)
    return h.inner?.x ?: -2
}
"#,
        r#"
value class Point(val x: Int, val y: Int)
enum class Opt { Some(tag: String?, p: Point?) }
fun f(): Int {
    val o = Opt.Some(null, null)
    return when (o) {
        is Opt.Some -> {
            val p = o.p
            p?.x ?: -3
        }
    }
}
"#,
        r#"
value class Point(val x: Int, val y: Int)
value class Outer(val inner: Point?)
fun f(): Int {
    val b = Box(Outer(null))
    return b.value.inner?.x ?: -4
}
"#,
        r#"
class Reader(val base: Int) {
    fun read(flag: Boolean?): Int = if (flag == null) this.base else 0
}
value class Row(val n: Int?)
fun f(r: Reader?): Row = Row(r?.read(null))
"#,
    ] {
        let (result, routed) =
            crate::ssa::refine_subset_tests::routing::routes_from_entry(source, "f");
        assert!(
            routed.iter().any(|name| name.starts_with("koven.p.f.d")),
            "expected Refine route for:
{source}"
        );
        if let Err(err) = result {
            panic!(
                "expected SSA lowering for:
{source}: {err:?}"
            );
        }
    }
}

#[test]
fn floating_and_nullable_floating_multi_arm_when_route_through_refine() {
    for source in [
        r#"
fun f(x: Double?, target: Double): Int = when (x) {
    null -> -1
    0.0 -> 0
    1.5 -> 1
    target -> 2
    else -> if (x > 2.0) { 3 } else { 4 }
}
"#,
        r#"
fun f(x: Float?): Int = when (x) {
    -2.5f -> 1
    null -> 0
    0.5f -> 2
    else -> if (x > 0.0f) { 3 } else { 4 }
}
"#,
        r#"
fun f(x: Double?): Int {
    var out = 0
    when (x) {
        null -> { out = -1 }
        1.25 -> { out = 1 }
    }
    return out
}
"#,
        r#"
fun f(x: Double): Int = when (x) {
    0.0 -> 0;
    -1.5 -> 1
    else -> 2
}
"#,
    ] {
        let (result, routed) =
            crate::ssa::refine_subset_tests::routing::routes_from_entry(source, "f");
        assert!(
            routed.iter().any(|name| name.starts_with("koven.p.f.d")),
            "expected Refine route for:
{source}"
        );
        if let Err(err) = result {
            panic!(
                "expected SSA lowering for:
{source}: {err:?}"
            );
        }
    }
}

/// SPEC-1525：借用的 `Box<T>?` 与可空 class 一样，按空指针分流。
#[test]
fn borrowed_nullable_box_when_lowers_through_refine() {
    let source = r#"
value class Cell(val n: Int)
fun entry(x: Box<Cell>?): Int { return when (x) { null -> 1
    else -> 2 } }
"#;
    let (result, routed) = super::routing::routes_from_entry(source, "entry");
    assert!(
        routed
            .iter()
            .any(|name| name.starts_with("koven.p.entry.d")),
        "{routed:?}"
    );
    if let Err(error) = result {
        panic!("{source}: {error:?}");
    }
}
