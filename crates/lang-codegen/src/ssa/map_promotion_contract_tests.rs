//! Map operand adaptation preserves the registered nullable storage identity.
use super::{
    borrow_memory_test_support::single as memory_unit, borrow_storage_contract_tests::unit,
    model::*, verify::verify_program,
};

const DIRECT: &str = "class Token(val n: Int)\nfun entry() { var m = mutableMapOf<String, Token?>(); m.put(\"key\", Token(7)) }";

const WARMED_INLINE: &str = "fun warm() { var values = mutableMapOf<String, Int>(); val previous = values[\"key\"] }\nfun entry() { warm(); var m = mutableMapOf<String, Int?>(); m.put(\"key\", 7) }";

#[test]
fn nullable_map_scalar_slots_reuse_registered_query_storage() {
    for result in [memory_unit(WARMED_INLINE), unit(WARMED_INLINE)] {
        let program = result.unwrap();
        verify_program(&program).unwrap();
        let module = &program.modules[0];
        let mut slots = module.types.iter().filter_map(|ty| match ty {
            SsaTypeKind::MapContainer { value, .. } => module.map_result_value(*value),
            _ => None,
        });
        let payload = slots
            .next()
            .expect("nullable Map value uses the registered result");
        assert!(matches!(
            module.type_kind(payload),
            Some(SsaTypeKind::Integer {
                bits: 32,
                signed: true
            })
        ));
        assert!(slots.next().is_none());
        crate::llvm::render_verified_program(&program).unwrap();
    }
}

#[test]
fn nullable_map_inline_string_slot_is_canonical_with_or_without_a_cached_remove_result() {
    for source in [
        "fun entry() { var m = mutableMapOf<String, String?>(); m.put(\"key\", \"value\".clone()) }",
        "fun warm() { var values = mutableMapOf<String, String>(); val previous = values.remove(\"key\") }\nfun entry() { warm(); val flag = true; var m = mutableMapOf<String, String?>(); m.put(\"key\", \"value\".clone()) }",
    ] {
        for result in [memory_unit(source), unit(source)] {
            let program = result.unwrap();
            verify_program(&program).unwrap();
            let module = &program.modules[0];
            let mut slots = module.types.iter().filter_map(|ty| match ty {
                SsaTypeKind::MapContainer { value, .. }
                    if !matches!(module.type_kind(*value), Some(SsaTypeKind::StringOwner)) =>
                {
                    Some(*value)
                }
                _ => None,
            });
            let slot = slots.next().expect("nullable String slot");
            assert!(slots.all(|other| other == slot));
            assert_eq!(module.map_result_value(slot), None);
            assert!(matches!(
                module.type_kind(slot),
                Some(SsaTypeKind::InlineNullable { inner, niche: true })
                    if matches!(module.type_kind(*inner), Some(SsaTypeKind::StringOwner))
            ));
            crate::llvm::render_verified_program(&program).unwrap();
        }
    }
}

#[test]
fn nullable_map_cached_owned_results_cannot_enable_inline_product_storage() {
    let source = "value class Packet(val text: String)\nfun warm() { var values = mutableMapOf<String, Packet>(); val previous = values.remove(\"key\") }\nfun entry() { warm(); val flag = true; var m = mutableMapOf<String, Packet?>(); m.put(\"key\", Packet(\"value\".clone())) }";
    for result in [memory_unit(source), unit(source)] {
        let error = result
            .err()
            .expect("cached result cannot enable Packet? storage");
        assert_eq!(error.kind, super::LoweringErrorKind::UnsupportedNode);
        assert!(error.span.is_some());
    }
}

#[test]
fn nullable_map_promotion_memory_direct_constructor() {
    assert_promotion(&memory_unit(DIRECT).unwrap());
}

#[test]
fn nullable_map_promotion_unit_direct_constructor() {
    assert_promotion(&unit(DIRECT).unwrap());
}

#[test]
fn nullable_map_promotion_generic_storage_transfers_constructor_and_local_owners() {
    for case in crate::native_map_promotion_cases::cases() {
        for (label, result) in [
            ("memory", memory_unit(case.source)),
            ("rooted", unit(case.source)),
        ] {
            let program = result.unwrap_or_else(|error| panic!("{}/{label}: {error:?}", case.name));
            assert_promotion(&program);
            let entry = program.modules[0]
                .functions
                .iter()
                .find(|f| f.name.contains("entry"))
                .unwrap();
            assert_eq!(
                entry
                    .instructions
                    .iter()
                    .filter(|i| matches!(i.operation, Operation::NullableWrap { .. }))
                    .count(),
                2
            );
        }
    }
}

#[test]
fn nullable_map_promotion_preserves_inline_product_rejection() {
    for text in [
        "value class Packet(val text: String)\nfun entry() { var m = mutableMapOf<String, Packet?>(); m.put(\"key\", Packet(\"value\".clone())) }",
        "value class Coordinate(val x: Int)\nfun entry() { var m = mutableMapOf<String, Coordinate?>(); m.put(\"key\", Coordinate(7)) }",
    ] {
        for result in [memory_unit(text), unit(text)] {
            let error = result.err().expect("inline nullable ABI stays unsupported");
            assert_eq!(error.kind, super::LoweringErrorKind::UnsupportedNode);
            assert!(error.span.is_some());
        }
    }
}

fn assert_promotion(program: &Program) {
    verify_program(program).unwrap();
    let entry = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains("entry"))
        .unwrap();
    let (owner, wrapped, wrap_index) = entry
        .instructions
        .iter()
        .enumerate()
        .find_map(|(index, instruction)| {
            let Operation::NullableWrap { owner, .. } = instruction.operation else {
                return None;
            };
            let [EntityId::Value(wrapped)] = instruction.results.as_slice() else {
                panic!("one nullable owner")
            };
            Some((owner, *wrapped, index))
        })
        .unwrap();
    assert_ne!(owner, wrapped);
    let put = entry
        .instructions
        .iter()
        .position(|i| matches!(i.operation, Operation::MapPut { value, .. } if value == wrapped))
        .unwrap();
    assert!(wrap_index < put);
    assert!(!entry.instructions.iter().any(|i| matches!(i.operation, Operation::Drop { owner: dropped } if dropped == owner || dropped == wrapped)));
    assert!(!entry.instructions.iter().any(|i| matches!(
        i.operation,
        Operation::Copy { .. } | Operation::SharedRetain { .. }
    )));
    crate::llvm::render_verified_program(program).unwrap();
}
