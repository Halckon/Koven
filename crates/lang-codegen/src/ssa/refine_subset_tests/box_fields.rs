//! 内建 Box 的字段读取只复制叶子，载荷及相邻资源保留在原位。
use super::{Operation, route};
use crate::ssa::model::{EntityId, LoanKind, PlaceAccess, TerminatorKind};

#[test]
fn box_payload_field_ends_before_its_parent_loan() {
    for (parameter, owned) in [("boxed: Box<Item>", false), ("own boxed: Box<Item>", true)] {
        let source = format!(
            "class Guard\nvalue class Item(val guard: Guard, val n: Int?)\n\
             fun f({parameter}): Int? = ((boxed).value).n"
        );
        let (result, routed) = route(&source);
        let program = result.expect("Box field lowering");
        assert!(routed, "{source}");
        crate::ssa::verify::verify_program(&program).unwrap();
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.f.d"))
            .unwrap();
        let code = &function.instructions;
        let field = code
            .iter()
            .find(|i| matches!(i.operation, Operation::SharedFieldLoan { field: 1, .. }))
            .expect("only the second field is borrowed");
        let Operation::SharedFieldLoan { base, .. } = field.operation else {
            unreachable!()
        };
        let [EntityId::Loan(leaf)] = field.results.as_slice() else {
            panic!("field loan")
        };
        let definition = |result| {
            &code
                .iter()
                .find(|i| i.results.as_slice() == [result])
                .expect("loan source")
                .operation
        };
        match definition(EntityId::Loan(base)) {
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } if owned => {
                assert!(matches!(
                    definition(EntityId::Place(*place)),
                    Operation::HeapPayloadPlace { .. }
                ));
            }
            Operation::SharedHeapPayloadLoan { .. } if !owned => {}
            other => panic!("unexpected Box payload source {other:?}"),
        }
        let pos = |op| code.iter().position(|i| i.operation == op).unwrap();
        let read = pos(Operation::Read {
            source: PlaceAccess::Loan(*leaf),
        });
        let end = pos(Operation::BorrowEnd { loan: *leaf });
        assert!(read < end && end < pos(Operation::BorrowEnd { loan: base }));
        assert_eq!(
            code.iter()
                .filter(|i| matches!(i.operation, Operation::Read { .. }))
                .count(),
            1
        );
    }
}

#[test]
fn box_payload_safe_member_branches_on_the_field_loan() {
    let (result, routed) = route(
        "class User(val score: Int)\nvalue class Holder(val user: User?)\n\
         fun f(boxed: Box<Holder>): Int? = (boxed.value.user)?.score",
    );
    assert!(routed);
    let program = result.expect("borrowed nullable class field");
    crate::ssa::verify::verify_program(&program).unwrap();
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .unwrap();
    let entry = &function.blocks[0];
    let TerminatorKind::NullableLoanBranch {
        source,
        when_null,
        when_non_null,
        view,
    } = &entry.terminator.as_ref().unwrap().kind
    else {
        panic!("branch on a loan of the nullable user")
    };
    assert!(function.instructions.iter().any(|i| {
        i.results == [EntityId::Loan(*source)]
            && matches!(i.operation, Operation::SharedFieldLoan { field: 0, .. })
    }));
    let present = function.block(when_non_null.target).unwrap();
    let absent = function.block(when_null.target).unwrap();
    let mut reads = function.instructions.iter().filter(
        |i| matches!(i.operation, Operation::SharedHeapFieldLoan { base, .. } if base == *view),
    );
    assert_eq!(reads.next().unwrap().block, present.id);
    assert!(reads.next().is_none());
    let join = |block: &crate::ssa::model::Block| {
        let TerminatorKind::Branch(edge) = &block.terminator.as_ref().unwrap().kind else {
            panic!("both arms rejoin before releasing the user and payload")
        };
        edge.target
    };
    assert_eq!(join(absent), join(present));
    let ends = |block| {
        function
            .instructions
            .iter()
            .filter(|i| i.block == block && matches!(i.operation, Operation::BorrowEnd { .. }))
            .count()
    };
    assert_eq!(ends(absent.id), 0);
    assert_eq!(ends(present.id), 2);
    assert_eq!(ends(join(present)), 2);
}

#[test]
fn box_payload_field_reads_leave_the_shell_and_sibling_for_unbox() {
    use crate::native_tests::boxed_enum_tests::{
        assert_success, lower_to_llvm, run_counted_allocations_in_order,
    };
    let source = r#"class Guard(val id: Int) { deinit() { println("drop") } }
value class Item(val guard: Guard, val n: Int?)
fun read(boxed: Box<Item>): Int = boxed.value.n ?: -1
fun entry(): Unit {
    val boxed = Box(Item(Guard(1), 0))
    if (read(boxed) == 0 && (boxed.value.n ?: -1) == 0) { println("zero") }
    val item = boxed.unbox()
    println("done")
}
"#;
    let llvm = lower_to_llvm("box-field.ko", source);
    // Guard was allocated first. Unbox releases only the second allocation.
    let run = run_counted_allocations_in_order(&llvm, &[1, 0]);
    assert_success(&run, b"zero\ndone\ndrop\n");
}

#[test]
fn value_class_and_box_move_only_field_borrow_arguments_run_with_exact_drops() {
    use crate::native_tests::{boxed_enum_tests::assert_success, emit_link_and_run};
    let source = r#"class Tok(val n: Int) { deinit() { println("drop ${this.n}") } }
value class Wrap(val tok: Tok)
value class Pair(val s: String, val k: Int)
class Inner(val tok: Tok)
class Outer(val inner: Inner)

fun showTok(t: Tok) { println("tok=${t.n}") }
fun showStr(s: String) { println("str=${s}") }
fun fromOwnWrap(own w: Wrap) { showTok(w.tok) }
fun fromBorrowBox(b: Box<Pair>) { showStr(b.value.s) }

fun entry(): Unit {
    val w = Wrap(Tok(7))
    showTok(w.tok)
    fromOwnWrap(Wrap(Tok(8)))

    val b = Box(Pair("boxed", 3))
    showStr(b.value.s)
    fromBorrowBox(b)

    val b2 = Box(Wrap(Tok(9)))
    showTok(b2.value.tok)

    val o = Outer(Inner(Tok(5)))
    showTok(o.inner.tok)
}
"#;
    let run = emit_link_and_run("b12-field-borrow.ko", source, "entry");
    assert_success(
        &run,
        b"tok=7\ntok=8\ndrop 8\nstr=boxed\nstr=boxed\ntok=9\ntok=5\ndrop 5\ndrop 9\ndrop 7\n",
    );
}

#[test]
fn rc_of_box_payload_reads_and_drops_once() {
    use crate::native_tests::{boxed_enum_tests::assert_success, emit_link_and_run};
    let source = r#"class Tok(val id: Int) { deinit() { println("d:${id}") } }
value class Pair(val a: Int, val b: Int)
value class Wrap(val t: Tok)

fun readWrap(borrow w: Wrap): Int = w.t.id

fun entry(): Unit {
    val rcCopy = Rc(Box(Pair(1, 2)))
    val p = rcCopy.value.value
    println("c:${p.a + p.b}:${rcCopy.value.value.a}")

    val rcMove = Rc(Box(Wrap(Tok(4))))
    val shared = rcMove.share()
    println("m:${shared.value.value.t.id}:${readWrap(rcMove.value.value)}")

    val nested = Rc(Rc(Box(Wrap(Tok(7)))))
    println("n:${nested.value.value.value.t.id}")
}
"#;
    let run = emit_link_and_run("rc-of-box-value.ko", source, "entry");
    assert_success(&run, b"c:3:1\nm:4:4\nn:7\nd:7\nd:4\n");
}

#[test]
fn temporary_box_payload_fields_read_and_drop_once() {
    use crate::native_tests::{boxed_enum_tests::assert_success, emit_link_and_run};
    let source = r#"class Tok(val id: Int) { deinit() { println("d:${id}") } }
value class Pair(val a: Int, val b: Int)
value class Wrap(val t: Tok)

fun makePair(): Box<Pair> = Box(Pair(5, 6))
fun makeWrap(id: Int): Box<Wrap> = Box(Wrap(Tok(id)))
fun readWrap(borrow w: Wrap): Int = w.t.id

fun entry(): Unit {
    val flag = true
    println("c:${makePair().value.a}:${(if (flag) Box(Pair(7, 8)) else Box(Pair(9, 10))).value.b}")
    println("m:${makeWrap(9).value.t.id}")
    println("d:${Box(Wrap(Tok(3))).value.t.id}")
    println("i:${(if (flag) Box(Wrap(Tok(5))) else Box(Wrap(Tok(6)))).value.t.id}")
    println("b:${readWrap(makeWrap(12).value)}")
}
"#;
    let run = emit_link_and_run("temp-box-fields.ko", source, "entry");
    assert_success(&run, b"c:5:8\nd:9\nm:9\nd:3\nd:3\nd:5\ni:5\nd:12\nb:12\n");
}
