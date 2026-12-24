use super::route;
use crate::ssa::model::SsaTypeKind;

/// SPEC-0946：普通类的直接 `Long?` 字段走普通 Unit → Refine，并复用 ADR-0033 的内联可空布局
/// （无 niche 的存在位 + 标量载荷），而不是可空堆句柄或另起的新布局。
#[test]
fn nullable_scalar_class_field_refines_with_the_inline_presence_layout() {
    let source = r#"
class Entry(val name: String, val size: Long?)
fun f(): Long {
    val present = Entry("a", 7L)
    val absent = Entry("b", null)
    val size = present.size
    if (size == null || absent.size != null) { return 0L }
    return size
}
"#;
    let (program, refined) = route(source);
    assert!(
        refined,
        "the nullable scalar field class participates in Refine"
    );
    let program = program.expect("the nullable scalar field lowers");
    let module = &program.modules[0];
    let payload_fields = module
        .types
        .iter()
        .find_map(|kind| match kind {
            SsaTypeKind::HeapOwner {
                payload: Some(payload),
                ..
            } => match module.type_kind(*payload) {
                Some(SsaTypeKind::Aggregate { fields, .. }) if fields.len() == 2 => Some(fields),
                _ => None,
            },
            _ => None,
        })
        .expect("the Entry payload has its two declared fields");
    let Some(SsaTypeKind::InlineNullable {
        inner,
        niche: false,
    }) = module.type_kind(payload_fields[1])
    else {
        panic!("size uses the inline nullable presence layout");
    };
    assert_eq!(
        module.type_kind(*inner),
        Some(&SsaTypeKind::Integer {
            bits: 64,
            signed: true
        })
    );
    crate::llvm::render_verified_program(&program).expect("the nullable field LLVM verifies");
}

#[test]
fn nullable_element_assertion_omits_the_unreachable_read_and_null_check() {
    use crate::ssa::model::{Operation, TerminatorKind};

    let (program, refined) = route("fun f(xs: List<Int?>): Int = xs[return 7]!!");
    let program = program.expect("the index returns before any payload can be extracted");
    assert!(refined);
    let f = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .unwrap();
    assert!(f.instructions.iter().all(|i| !matches!(
        i.operation,
        Operation::ContainerElementPlace { .. } | Operation::NullableTake { .. }
    )));
    assert!(f.blocks.iter().all(|b| matches!(
        b.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return { .. }
    )));
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn move_only_element_index_returns_without_a_place_or_payload_in_both_layouts() {
    use super::{routes_from_entry, routes_with_sibling};
    use crate::ssa::model::{Operation, TerminatorKind};

    let provider = r#"fun take(xs: List<String?>): String = (xs[return "early"])!!"#;
    let caller = r#"fun entry() { val xs = listOf<String?>("a"); println(take(xs)) }"#;
    let single = routes_from_entry(&format!("{provider}\n{caller}"), "entry");
    let project = routes_with_sibling(&format!("import q.take\n{caller}"), provider, false);
    for (result, routes) in [single, project] {
        let program = result.expect("an early index return cannot consume an element");
        crate::ssa::verify::verify_program(&program).unwrap();
        let take = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".take.d"))
            .unwrap();
        assert!(routes.contains(&take.name), "{routes:?}");
        assert!(take.instructions.iter().all(|i| !matches!(
            i.operation,
            Operation::ContainerElementPlace { .. }
                | Operation::Read { .. }
                | Operation::NullableIsNull { .. }
                | Operation::NullableTake { .. }
        )));
        assert!(take.blocks.iter().all(|b| matches!(
            b.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { .. }
        )));
        crate::llvm::render_verified_program(&program).unwrap();
    }
}

#[test]
fn diverging_field_index_retires_the_projection_before_delivering_its_owner() {
    use crate::ssa::model::{EntityId, Operation};

    for (ty, item, suffix) in [("Int?", "1", ""), ("String?", r#""a""#, "!!")] {
        let source = format!(
            r#"class Holder(val xs: List<{ty}>)
fun consume(own h: Holder) {{ println("consume") }}
fun f() {{
    val h = Holder(listOf<{ty}>({item}))
    (h.xs)[if (true) {{ consume(h); return }} else return]{suffix}
}}
"#
        );
        let (program, refined) = route(&source);
        let program = program.expect("the index transfers the owner before any element is read");
        assert!(refined);
        crate::ssa::verify::verify_program(&program).unwrap();
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.f.d"))
            .unwrap();
        let mut projection = None;
        let mut ended = false;
        let mut called = false;
        for i in &f.instructions {
            match &i.operation {
                Operation::BorrowBegin { .. } => {
                    let [EntityId::Loan(loan)] = i.results.as_slice() else {
                        panic!("the field projects a loan")
                    };
                    projection = Some(*loan);
                }
                Operation::BorrowEnd { loan } if projection == Some(*loan) => ended = true,
                Operation::DirectCall { .. } => {
                    assert!(ended, "the callee may consume the entire holder");
                    called = true;
                }
                Operation::ContainerElementPlace { .. } => panic!("unreachable element read"),
                _ => {}
            }
        }
        assert!(called);
        crate::llvm::render_verified_program(&program).unwrap();
    }
}

#[test]
fn field_index_branch_carries_one_projection_to_the_read_or_the_early_end() {
    let source = r#"class Holder(val xs: List<Int?>)
fun consume(own h: Holder) {}
fun f(b: Boolean) {
    val h = Holder(listOf<Int?>(7))
    h.xs[if (b) { consume(h); return } else 0]!!
}
"#;
    assert_field_index_projection(source);
}

#[test]
fn field_index_predicate_releases_the_projection_before_the_argument_transfers_its_owner() {
    let source = r#"class Holder(val xs: List<Int?>)
fun consume(own h: Holder): Int = 3
fun pred(n: Int): Boolean = true
fun f(b: Boolean): Int {
    val h = Holder(listOf<Int?>(7))
    val v = h.xs[if (b && pred(return consume(h))) 1 else 0]!!
    return v
}
"#;
    assert_field_index_projection(source);
}

fn assert_field_index_projection(source: &str) {
    use super::from_same_producer;
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};

    let (program, refined) = route(source);
    let program = program.expect("only the returning arm delivers the holder");
    assert!(refined);
    crate::ssa::verify::verify_program(&program).unwrap();
    let f = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .unwrap();
    let mut projections = f
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::BorrowBegin { .. }));
    let projection = projections
        .next()
        .expect("borrow the field before the condition");
    assert!(
        projections.next().is_none(),
        "the read must not reopen the field"
    );
    let [loan @ EntityId::Loan(_)] = projection.results.as_slice() else {
        panic!("field loan")
    };
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &f.blocks[projection.block.index()]
        .terminator
        .as_ref()
        .unwrap()
        .kind
    else {
        panic!("index splits after projection")
    };
    for edge in [when_true, when_false] {
        assert!(edge.arguments.contains(loan));
    }
    let mut calls = f
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::DirectCall { .. }));
    let call = calls.next().expect("transfer the holder");
    let consume = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains(".consume.d"))
        .unwrap();
    assert!(matches!(call.operation, Operation::DirectCall { callee, .. } if callee == consume.id));
    assert!(calls.next().is_none(), "the predicate cannot dispatch");
    assert_eq!(call.block, when_true.target);
    let mut reads = f.instructions.iter().filter_map(|i| match i.operation {
        Operation::ContainerElementPlace { owner, .. } => Some((i, owner)),
        _ => None,
    });
    let (read, owner) = reads.next().expect("checked normal read");
    assert!(reads.next().is_none());
    assert_ne!(read.block, call.block);
    assert!(from_same_producer(f, owner, *loan));
    let ends = f.instructions.iter().filter(|i| matches!(i.operation,
        Operation::BorrowEnd { loan: id } if from_same_producer(f, EntityId::Loan(id), *loan)
    )).collect::<Vec<_>>();
    assert_eq!(ends.len(), 2);
    assert!(
        ends.iter()
            .any(|end| end.block == call.block && end.id.index() < call.id.index())
    );
    assert!(
        ends.iter()
            .any(|end| end.block == read.block && end.id.index() > read.id.index())
    );
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn nullable_unit_assertion_only_takes_the_checked_element_on_the_present_edge() {
    use crate::ssa::model::{AbortReason, EntityId, Operation, PlaceAccess, TerminatorKind};

    let (program, refined) = route("fun f(xs: List<Unit?>) { (xs[0])!! }");
    let program = program.expect("the nullable element lowers");
    assert!(refined);
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = &program.modules[0];
    let function = module
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.f.d"))
        .unwrap();
    let mut places = function
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::ContainerElementPlace { .. }));
    let [EntityId::Place(place)] = places.next().unwrap().results.as_slice() else {
        panic!("checked index produces an element place")
    };
    assert!(places.next().is_none());
    let read = function
        .instructions
        .iter()
        .find(|i| {
            matches!(
                i.operation,
                Operation::Read { source: PlaceAccess::Place(id) } if id == *place
            )
        })
        .unwrap();
    let [value @ EntityId::Value(result)] = read.results.as_slice() else {
        panic!("element read preserves presence")
    };
    let ty = function.entity(*value).unwrap().ty.semantic_type();
    assert!(matches!(
        module.type_kind(ty),
        Some(SsaTypeKind::InlineNullable { inner, niche: false })
            if module.type_kind(*inner) == Some(&SsaTypeKind::Unit)
    ));
    let branch = function
        .block(read.block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap();
    let TerminatorKind::NullableBranch {
        owner,
        when_null,
        when_non_null,
        view,
    } = &branch.kind
    else {
        panic!("test the original nullable read")
    };
    assert_eq!(owner, result);
    let absent = function.block(when_null.target).unwrap();
    assert!(absent.instructions.is_empty());
    assert_eq!(
        absent.terminator.as_ref().unwrap().abort,
        Some(AbortReason::Text("null assertion failed".to_owned()))
    );
    let mut takes = function
        .instructions
        .iter()
        .filter_map(|i| match i.operation {
            Operation::NullableTake { owner, proof } => Some((i.block, owner, proof)),
            _ => None,
        });
    let (block, owner, proof) = takes.next().expect("successful extraction");
    assert!(takes.next().is_none());
    assert_eq!((block, proof), (when_non_null.target, *view));
    assert!(super::from_same_producer(
        function,
        EntityId::Value(owner),
        *value
    ));
    crate::llvm::render_verified_program(&program).expect("nullable Unit assertion LLVM verifies");
}

#[test]
fn nullable_unit_constructor_wraps_the_completed_read_before_storing_the_field() {
    use crate::ssa::model::{EntityId, Operation};

    for kind in ["class", "value class"] {
        let source = format!(
            "{kind} Holder(val item: Unit?)\nfun f(xs: List<Unit>): Holder = Holder(xs[0])"
        );
        let (program, refined) = route(&source);
        let program = program.expect("a checked Unit read supplies the constructor field");
        assert!(refined, "{source}");
        let module = &program.modules[0];
        let function = module
            .functions
            .iter()
            .find(|function| function.name.starts_with("koven.p.f.d"))
            .unwrap();
        let mut instructions = function.instructions.iter();
        assert!(
            instructions.any(|i| matches!(i.operation, Operation::ContainerElementPlace { .. }))
        );
        let wrap = instructions
            .find(|i| matches!(i.operation, Operation::NullableWrap { .. }))
            .expect("a completed read supplies the presence bit");
        let [value @ EntityId::Value(field)] = wrap.results.as_slice() else {
            panic!("one wrapped Unit")
        };
        let ty = function.entity(*value).unwrap().ty.semantic_type();
        assert!(matches!(
            module.type_kind(ty),
            Some(SsaTypeKind::InlineNullable { inner, niche: false })
                if module.type_kind(*inner) == Some(&SsaTypeKind::Unit)
        ));
        assert!(instructions.any(|i| matches!(
            &i.operation,
            Operation::AggregateConstruct { fields, .. } if fields.as_slice() == [*field]
        )));
        crate::llvm::render_verified_program(&program).expect("the checked Unit field verifies");
    }
}

#[test]
fn temporary_value_field_tests_the_projected_presence_after_the_checked_read() {
    use crate::ssa::model::{EntityId, Operation};

    let source = r#"value class Pair(val left: Unit?, val right: Unit?)
fun f(xs: List<Unit>): Boolean = ((Pair(right = xs[0], left = null))).right == null"#;
    let (program, refined) = route(source);
    let program = program.expect("a temporary value class projects its whole nullable field");
    assert!(refined);
    let module = &program.modules[0];
    let function = module
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .unwrap();
    let mut code = function.instructions.iter();
    assert!(code.any(|i| matches!(i.operation, Operation::ContainerElementPlace { .. })));
    let wrap = code
        .find(|i| matches!(i.operation, Operation::NullableWrap { .. }))
        .expect("a completed Unit read supplies the presence bit");
    let [EntityId::Value(present)] = wrap.results.as_slice() else {
        panic!("one wrapped Unit")
    };
    let pair = code
        .find(|i| {
            matches!(&i.operation, Operation::AggregateConstruct { fields, .. }
            if fields.get(1) == Some(present))
        })
        .expect("the first argument initializes the second field");
    let [EntityId::Value(owner)] = pair.results.as_slice() else {
        panic!("one temporary value")
    };
    let field = code
        .find(|i| {
            matches!(i.operation, Operation::AggregateProject { aggregate, field: 1 }
            if aggregate == *owner)
        })
        .expect("project the declared field of this temporary");
    let [value @ EntityId::Value(projected)] = field.results.as_slice() else {
        panic!("one nullable field")
    };
    let ty = function.entity(*value).unwrap().ty.semantic_type();
    assert!(matches!(
        module.type_kind(ty),
        Some(SsaTypeKind::InlineNullable { inner, niche: false })
            if module.type_kind(*inner) == Some(&SsaTypeKind::Unit)
    ));
    assert!(code.any(
        |i| matches!(i.operation, Operation::NullableIsNull { owner } if owner == *projected)
    ));
    crate::llvm::render_verified_program(&program).expect("temporary field LLVM verifies");
}

#[test]
fn temporary_value_field_preserves_effects_presence_and_bounds() {
    use crate::native_tests::emit_link_and_run;
    use std::os::unix::process::ExitStatusExt;

    let source = r#"value class Holder(val item: Unit?)
value class Pair(val a: Unit?, val b: Unit?)
fun index(): Int { println("index"); return 0 }
fun main() {
    if (Holder(println("direct")).item == null) { error("missing") }
    val xs = listOf(println("source"))
    if ((((Pair(b = (xs[index()]), a = println("later")))).b) == null) { error("lost") }
    if (Pair(println("other"), null).b != null) { error("made up") }
    println("after")
}
"#;
    let run = emit_link_and_run("projection.ko", source, "main");
    assert!(run.status.success(), "{run:?}");
    assert_eq!(run.stdout, b"direct\nsource\nindex\nlater\nother\nafter\n");
    assert!(run.stderr.is_empty());

    let invalid = source.replace("return 0", "return -1");
    let run = emit_link_and_run("projection.ko", &invalid, "main");
    assert_eq!(run.status.signal(), Some(6), "{run:?}");
    assert_eq!(run.stdout, b"direct\nsource\nindex\n");
    assert!(
        run.stderr
            .starts_with(b"abort: index -1 out of bounds for size 1\n")
    );
}

#[test]
fn temporary_value_field_keeps_the_nullable_scalar_payload() {
    let source = r#"value class Holder(val item: Int?)
fun main() {
    val n = Holder(42).item
    if (n == null || n != 42 || Holder(null).item != null) { error("wrong int") }
    println("after")
}
"#;
    assert_eq!(
        crate::ssa::refine_tests::run(source),
        ("after\n".to_owned(), Some(0))
    );
}

#[test]
fn temporary_value_field_borrows_and_drops_a_move_only_owner_once() {
    let source = r#"class Guard { deinit() { println("drop") } }
value class Holder(val item: Unit?, val guard: Guard)
fun f(): Unit? = Holder(null, Guard()).item
fun main() {
    if (f() != null) { error("bad") }
    println("after")
}
"#;
    assert!(route(source).1);
    // SPEC-1366：字段经借用读出，父对象整体析构一次，不会因复制所有者而析构两次。
    assert_eq!(
        crate::ssa::refine_tests::run(source),
        ("drop\nafter\n".to_owned(), Some(0))
    );
}

#[test]
fn temporary_value_field_uses_the_owned_call_result_after_argument_cleanup() {
    let source = r#"class Guard { deinit() { println("drop") } }
value class Holder(val item: Unit?)
fun factory(guard: Guard): Holder { println("factory"); return Holder(null) }
fun main() {
    if (null != ((factory(Guard()))).item) { error("bad") }
    println("after")
}
"#;
    assert_eq!(
        crate::ssa::refine_tests::run(source),
        ("factory\ndrop\nafter\n".to_owned(), Some(0))
    );
}

#[test]
fn temporary_value_field_does_not_retype_null_in_a_sibling() {
    let source = r#"value class Pair(val number: Int?, val flag: Boolean?)
value class Packet(val number: Int?, val item: Unit?)
fun read(): Unit? { return Packet(null, println("source")).item }
fun main() {
    val number = Pair(42, null).number
    if (number != 42 || read() == null) { error("wrong") }
    println("after")
}
"#;
    assert_eq!(
        crate::ssa::refine_tests::run(source),
        ("source\nafter\n".to_owned(), Some(0))
    );
}
