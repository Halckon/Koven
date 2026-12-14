use super::*;
use crate::ssa::{
    model::MapContainerKind,
    verify::{VerifyErrorKind, verify_program},
};
use lang_frontend::source::SourceMap;

fn program(
    kind: LoanKind,
    shape: MapContainerKind,
    reborrow: bool,
    wrong_key: bool,
    field: bool,
) -> Program {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("map-mutation.ko", "m.put(1, 2)")
        .unwrap();
    let origin = Origin::Source(sources.span(source, 0, 11).unwrap());
    let mut program = Program::default();
    let id = program.add_module("main");
    let module = program.module_mut(id).unwrap();
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let key_ty = if wrong_key {
        module.intern_type(SsaTypeKind::Integer {
            bits: 64,
            signed: true,
        })
    } else {
        int
    };
    let map = module.add_map_container_type(shape, int, int).unwrap();
    let target = EntityType::Loan { kind, target: map };
    let field_types = field.then(|| {
        let payload = module
            .add_aggregate_type("Table.payload", vec![int, map])
            .unwrap();
        let owner = module.declare_heap_owner("Table").unwrap();
        module.define_heap_owner(owner, payload).unwrap();
        (owner, payload)
    });
    let receiver_type = field_types.map_or(target, |(owner, _)| EntityType::Value(owner));
    let id = module
        .add_function("put_in_field", Vec::new(), origin.clone())
        .unwrap();
    let function = module.function_mut(id).unwrap();
    let entry = function
        .add_block(
            vec![
                receiver_type,
                EntityType::Value(key_ty),
                EntityType::Value(int),
            ],
            origin.clone(),
        )
        .unwrap();
    let [receiver, EntityId::Value(key), EntityId::Value(value)] =
        *function.block(entry).unwrap().parameters.as_slice()
    else {
        panic!("exact mutation signature")
    };
    let loan = match (receiver, field_types) {
        (EntityId::Loan(loan), None) => loan,
        (EntityId::Value(owner), Some((_, payload))) => {
            let (_, places) = function
                .append_instruction(
                    entry,
                    Operation::HeapPayloadPlace { owner },
                    vec![EntityType::Place(payload)],
                    origin.clone(),
                )
                .unwrap();
            let EntityId::Place(base) = places[0] else {
                panic!("heap payload place")
            };
            let (_, places) = function
                .append_instruction(
                    entry,
                    Operation::FieldPlace { base, field: 1 },
                    vec![EntityType::Place(map)],
                    origin.clone(),
                )
                .unwrap();
            let EntityId::Place(place) = places[0] else {
                panic!("Map field place")
            };
            let (_, loans) = function
                .append_instruction(
                    entry,
                    Operation::BorrowBegin { place, kind },
                    vec![target],
                    origin.clone(),
                )
                .unwrap();
            let EntityId::Loan(loan) = loans[0] else {
                panic!("Map field loan")
            };
            loan
        }
        _ => panic!("unexpected receiver kind"),
    };
    let child = reborrow.then(|| {
        let (_, children) = function
            .append_instruction(
                entry,
                Operation::SharedReborrow { source: loan },
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: map,
                }],
                origin.clone(),
            )
            .unwrap();
        let [EntityId::Loan(child)] = children.as_slice() else {
            panic!("shared reborrow result")
        };
        *child
    });
    function
        .append_instruction(
            entry,
            Operation::MapPutInout { loan, key, value },
            Vec::new(),
            origin.clone(),
        )
        .unwrap();
    if let Some(loan) = child {
        function
            .append_instruction(
                entry,
                Operation::BorrowEnd { loan },
                Vec::new(),
                origin.clone(),
            )
            .unwrap();
    }
    if let EntityId::Value(owner) = receiver {
        for op in [Operation::BorrowEnd { loan }, Operation::Drop { owner }] {
            function
                .append_instruction(entry, op, Vec::new(), origin.clone())
                .unwrap();
        }
    }
    function
        .set_terminator(entry, TerminatorKind::Return { values: Vec::new() }, origin)
        .unwrap();
    program
}

#[test]
fn map_put_inout_requires_exclusive_mutable_map_and_exact_key() {
    for (kind, shape, wrong_key) in [
        (LoanKind::Shared, MapContainerKind::MutableMap, false),
        (LoanKind::Exclusive, MapContainerKind::Map, false),
        (LoanKind::Exclusive, MapContainerKind::MutableMap, true),
    ] {
        let errors = verify_program(&program(kind, shape, false, wrong_key, false)).unwrap_err();
        assert!(
            errors
                .errors
                .iter()
                .any(|e| matches!(e.kind, VerifyErrorKind::OperationContract { .. }))
        );
    }
}

#[test]
fn map_put_inout_requires_retiring_child_before_header_writeback() {
    let errors = verify_program(&program(
        LoanKind::Exclusive,
        MapContainerKind::MutableMap,
        true,
        false,
        false,
    ))
    .unwrap_err();
    assert!(
        errors
            .errors
            .iter()
            .any(|e| matches!(e.kind, VerifyErrorKind::LoanDependencyActive { .. }))
    );
    let admitted = program(
        LoanKind::Exclusive,
        MapContainerKind::MutableMap,
        false,
        false,
        false,
    );
    verify_program(&admitted).unwrap();
    assert!(crate::ssa::render::render_program(&admitted).contains("map.put.inout %l0, %v0, %v1"));
    let llvm = crate::llvm::render_verified_program(&admitted).unwrap();
    assert!(
        llvm.lines()
            .any(|line| line.contains("map.put.inout.header = load"))
    );
    assert!(
        llvm.lines().any(|line| line.contains("store")
            && line.contains("%map.put.inout")
            && line.contains("ptr %")),
        "{llvm}"
    );
}

#[test]
fn map_put_inout_accepts_the_actual_owned_heap_field() {
    let p = program(
        LoanKind::Exclusive,
        MapContainerKind::MutableMap,
        false,
        false,
        true,
    );
    verify_program(&p).unwrap();
    let llvm = crate::llvm::render_verified_program(&p).unwrap();
    assert!(
        llvm.lines()
            .any(|line| line.contains("map.put.inout.header = load") && line.contains("ptr %"))
    );
}
