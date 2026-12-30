use super::{EntityId, Operation, route};
use crate::ssa::model::{EntityType, SsaTypeKind};

#[test]
fn recursive_class_field_exchange_preserves_the_registered_nullable_owner() {
    let source = r#"
class Node(val item: Int, var next: Node?)
class Holder(var top: Node?, val count: Int) {
    inout fun take(): Node? = replace(&this.top, null)
}
fun f(): Int {
    val holder = Holder(Node(7, null), 1)
    val previous = holder.take()
    if (previous == null) { return 0 }
    return holder.count
}
"#;
    let (program, refined) = route(source);
    assert!(refined, "the recursive class participates in Refine");
    let program = program.expect("the recursive class exchange lowers");
    let module = &program.modules[0];
    let (function, exchange) = module
        .functions
        .iter()
        .find_map(|function| {
            let exchange = function.instructions.iter().find(|instruction| {
                matches!(
                    instruction.operation,
                    Operation::HeapReceiverFieldExchange { .. }
                )
            })?;
            Some((function, exchange))
        })
        .expect("the inout receiver exchanges its field in place");
    let [result @ EntityId::Value(_)] = exchange.results.as_slice() else {
        panic!("the exchange returns a nullable owner");
    };
    let EntityType::Value(nullable) = function.entity(*result).expect("the exchanged value").ty
    else {
        panic!("the exchange returns a value");
    };
    let Some(SsaTypeKind::NullableHandle { inner }) = module.type_kind(nullable) else {
        panic!("the recursive class uses the nullable handle representation");
    };
    let Some(SsaTypeKind::HeapOwner {
        payload: Some(payload),
        ..
    }) = module.type_kind(*inner)
    else {
        panic!("the ordinary class payload is defined");
    };
    let Some(SsaTypeKind::Aggregate { fields, .. }) = module.type_kind(*payload) else {
        panic!("the class payload has its declared fields");
    };
    assert_eq!(
        fields.get(1),
        Some(&nullable),
        "next reuses the same handle"
    );
    crate::llvm::render_verified_program(&program).expect("the recursive exchange LLVM verifies");
}

#[test]
fn mutually_recursive_nullable_classes_lower_and_verify() {
    let source = r#"
class A(val tag: Int, val b: B?) {
    deinit() { println("drop A ${this.tag}") }
}
class B(val tag: Int, val a: A?) {
    deinit() { println("drop B ${this.tag}") }
}

fun sumA(a: A?): Int {
    if (a == null) { return 0 }
    return a.tag + sumB(a.b)
}

fun sumB(b: B?): Int {
    if (b == null) { return 0 }
    return b.tag + sumA(b.a)
}

fun f(): Int {
    val a1 = A(1, null)
    val b1 = B(2, a1)
    val a2 = A(3, b1)
    return sumA(a2)
}
"#;
    let (program, refined) = route(source);
    assert!(
        refined,
        "mutually recursive nullable classes participate in Refine"
    );
    let program = program.expect("mutually recursive nullable classes lower");
    crate::llvm::render_verified_program(&program)
        .expect("mutually recursive nullable classes LLVM verifies");
}

#[test]
fn three_way_mutually_recursive_nullable_classes_lower_and_verify() {
    let source = r#"
class A(val tag: Int, val b: B?)
class B(val tag: Int, val c: C?)
class C(val tag: Int, val a: A?)

fun f(): Int {
    val a1 = A(1, null)
    val c1 = C(2, a1)
    val b1 = B(3, c1)
    val a2 = A(4, b1)
    return a2.tag
}
"#;
    let (program, refined) = route(source);
    assert!(
        refined,
        "three-way mutually recursive nullable classes participate in Refine"
    );
    let program = program.expect("three-way mutually recursive nullable classes lower");
    crate::llvm::render_verified_program(&program)
        .expect("three-way mutually recursive nullable classes LLVM verifies");
}
