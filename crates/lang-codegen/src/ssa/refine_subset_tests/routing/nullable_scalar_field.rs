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
