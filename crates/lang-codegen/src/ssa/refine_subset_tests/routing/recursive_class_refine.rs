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
