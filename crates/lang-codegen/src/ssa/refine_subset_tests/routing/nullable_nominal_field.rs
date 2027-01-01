//! A projected inline nullable keeps its presence bit and the original owner.
use super::{EntityId, Operation, route};
use crate::ssa::model::{PlaceAccess, SsaTypeKind};

#[test]
fn local_and_borrowed_fields_copy_the_whole_nullable() {
    let source = r#"
value class Cell<T>(val value: T)
enum class Mark { Code(n: Long), Empty }
value class Row(val cell: Cell<Double>?, val mark: Mark?)
fun f(row: Row): Row {
    val local = Row(null, Mark.Empty)
    val cell = (row).cell
    return Row(cell, local.mark)
}
"#;
    let (program, refined) = route(source);
    let program = program.expect("both optional fields lower");
    assert!(refined);
    let module = &program.modules[0];
    let function = module
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.f.d"))
        .unwrap();
    let code = &function.instructions;
    let field = code
        .iter()
        .position(|i| matches!(i.operation, Operation::SharedFieldLoan { field: 0, .. }))
        .expect("the shared parent lends just its first field");
    let [EntityId::Loan(loan)] = code[field].results.as_slice() else {
        panic!("one field loan")
    };
    let read = &code[field + 1];
    assert_eq!(
        read.operation,
        Operation::Read {
            source: PlaceAccess::Loan(*loan)
        }
    );
    assert_eq!(
        code[field + 2].operation,
        Operation::BorrowEnd { loan: *loan }
    );
    let local = code
        .iter()
        .find(|i| matches!(i.operation, Operation::AggregateProject { field: 1, .. }))
        .expect("the local projects its second field by value");
    for copy in [read, local] {
        let [value @ EntityId::Value(_)] = copy.results.as_slice() else {
            panic!("one copied field")
        };
        let ty = function.entity(*value).unwrap().ty.semantic_type();
        assert!(matches!(
            module.type_kind(ty),
            Some(SsaTypeKind::InlineNullable { niche: false, .. })
        ));
    }
    crate::llvm::render_verified_program(&program).expect("optional field copies verify");
}

#[test]
fn rebuilding_from_fields_preserves_presence_and_payload_across_calls() {
    let source = r#"
value class Point(val x: Double)
value class Cell<T>(val value: T)
enum class Mark { Code(n: Long), Found(point: Point), Empty }
value class Row(val point: Point?, val cell: Cell<Double>?, val mark: Mark?, val scalar: Double?)
fun check(row: Row) {
    val cell = row.cell
    val copy = Row(row.point, cell, row.mark, row.scalar)
    if (copy != row) { error("borrowed field") }
}
fun main() {
    val row = Row(Point(0.5), Cell(2.5), Mark.Code(4294967297L), 1.5)
    val copy = Row(row.point, row.cell, row.mark, row.scalar)
    if (copy != row) { error("local field") }
    check(row)
    check(Row(null, null, null, null))
    check(Row(null, Cell(0.0), Mark.Empty, null))
    check(Row(Point(0.0), null, Mark.Found(Point(3.5)), 0.0))
    println("ok")
}
"#;
    assert_eq!(
        crate::ssa::refine_tests::run(source),
        ("ok\n".to_owned(), Some(0))
    );
}

#[test]
fn optional_projection_stays_bounded_to_named_copyable_roots() {
    for body in [
        "fun f(): Point? = Row(null).point",
        "fun f(inout row: Row): Point? = row.point",
        "fun f(row: Row?): Point? = if (row != null) row.point else null",
        "fun view(row: Row): borrow Row from row = row\nfun f(row: Row): Point? { borrow val v = view(row); return v.point }",
    ] {
        let source = format!(
            "class Guard\nvalue class Point(val x: Double)\nvalue class Row(val point: Point?)\n{body}"
        );
        assert!(!route(&source).1, "{body}");
    }
}

/// SPEC-1523：含 MoveOnly 字段的值类同样可复制读取它的 Copyable 可空字段。
#[test]
fn a_move_only_value_class_copies_its_optional_field() {
    let source = "class Guard\nvalue class Point(val x: Double)\nvalue class Packet(val guard: Guard, val point: Point?)\nfun f(p: Packet): Point? = p.point";
    assert!(route(source).1);
}

/// SPEC-1370：Copyable 值类链上的可空叶子只复制读取，存在与缺值都保持原值。
#[test]
fn nested_copyable_value_class_projects_its_optional_leaf() {
    let source = r#"
value class Point(val x: Double)
value class Row(val point: Point?)
value class Outer(val row: Row)
fun f(outer: Outer): Point? = outer.row.point
fun main() {
    val present = f(Outer(Row(Point(1.5))))
    if (present != null) { println("${present.x}") }
    if (f(Outer(Row(null))) == null) { println("none") }
}
"#;
    assert_eq!(
        crate::ssa::refine_tests::run(source),
        ("1.5\nnone\n".to_owned(), Some(0))
    );
}

#[test]
fn a_nullable_resource_payload_still_cannot_be_moved_out_of_a_field() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    let declarations = r#"
class Guard { deinit() {} }
value class Payload(val guard: Guard)
value class Row(val field: Payload?)
"#;
    for (mode, code) in [("own ", "L0132"), ("", "L0133")] {
        let source = format!("{declarations}fun f({mode}row: Row): Payload? = row.field");
        let Err(rejection) = UnitSource::analyze("resource.ko", &source) else {
            panic!("a resource field cannot be copied")
        };
        let [("ownership", diagnostic)] = rejection.report.diagnostics.as_slice() else {
            panic!("{rejection:?}")
        };
        assert_eq!(diagnostic.code().to_string(), code);
        assert_eq!(
            rejection.sources.slice(diagnostic.primary_span()).unwrap(),
            "field"
        );
    }
}

#[test]
fn nullable_range_fields_in_value_class_route_and_lower() {
    for source in [
        r#"
value class H(val r: IntRange?)
fun f(h: H): IntRange = h.r ?: (1..3)
"#,
        r#"
value class HL(val r: LongRange?)
fun f(h: HL): LongRange = h.r ?: (1L..3L)
"#,
        r#"
value class H(val r: IntRange?)
fun f(h: H): Boolean = h.r == null
"#,
    ] {
        let (program, refined) = route(source);
        assert!(refined, "expected Refine route for:\n{source}");
        let program = program.expect("nullable range field lowers to SSA");
        crate::llvm::render_verified_program(&program).expect("nullable range field LLVM verifies");
    }
}

/// SPEC-1214：从枚举载荷或外层值类链式读取值类的可空内联字段（Int?/Double?/IntRange?）。
#[test]
fn chained_value_class_projection_reads_inline_nullable_leaf() {
    for source in [
        r#"
value class V(val x: Int?)
enum class E { A(v: V), B }
fun f(e: E): Int? = when (e) {
    is E.A -> e.v.x
    is E.B -> null
}
"#,
        r#"
value class V(val x: Int?)
enum class E { A(v: V), B }
fun f(e: E): Int = when (e) {
    is E.A -> e.v.x ?: -1
    is E.B -> 0
}
"#,
        r#"
value class V(val x: Double?, val r: IntRange?)
value class W(val v: V)
fun f(w: W): Double = w.v.x ?: -1.0
fun g(w: W): IntRange = w.v.r ?: (1..3)
"#,
    ] {
        let (program, refined) = route(source);
        assert!(refined, "expected Refine route for:\n{source}");
        let program = program.expect("chained inline nullable field lowers to SSA");
        crate::llvm::render_verified_program(&program)
            .expect("chained inline nullable field LLVM verifies");
    }
}
