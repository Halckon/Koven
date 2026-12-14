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
