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
