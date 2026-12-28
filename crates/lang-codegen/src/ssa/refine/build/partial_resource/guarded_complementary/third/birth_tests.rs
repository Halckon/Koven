//! Physical constructor identity negatives, not source route admission.
use super::*;
use crate::ssa::{
    model::{EntityId, Operation, Origin, Program, TerminatorKind},
    verify::verify_program,
};
use lang_frontend::source::SourceMap;

#[test]
fn guarded_third_birth_rejects_same_type_literal_and_payload_substitution() {
    let mut sources = SourceMap::new();
    let text = r#"Guard("third")"#;
    let source = sources.add_source("third.ko", text).unwrap();
    let formation = sources.span(source, 0, text.len()).unwrap();
    let literal = sources.span(source, 6, 13).unwrap();
    let mut program = Program::default();
    let module = program.add_module("third");
    let m = program.module_mut(module).unwrap();
    let string = m.add_string_owner_type();
    let aggregate = m.add_aggregate_type("Guard.fields", vec![string]).unwrap();
    let inner = m.declare_heap_owner("Guard").unwrap();
    m.define_heap_owner(inner, aggregate).unwrap();
    let mut body = RefinedBody::default();
    let peers = std::array::from_fn(|_| body.slot(EntityType::Value(inner)));
    let previous = body.slot(EntityType::Value(inner));
    let wrong_string = body.slot(EntityType::Value(string));
    let wrong_payload = body.slot(EntityType::Value(aggregate));
    let string_slot = body.slot(EntityType::Value(string));
    let payload = body.slot(EntityType::Value(aggregate));
    let allocated = body.slot(EntityType::Value(inner));
    let owner = body.slot(EntityType::Value(inner));
    let birth = ThirdBirth {
        bytes: b"third".to_vec(),
        literal,
        formation,
        types: [string, aggregate, inner],
    };
    let row = |op, result: Slot, span| RStmt {
        op,
        results: vec![result],
        span,
        loop_tag: None,
        fresh_loop_tag: None,
        loan_tag: None,
    };
    let rows = vec![
        row(ROp::Alias { source: previous }, peers[2], formation),
        row(
            ROp::StringLiteral {
                string,
                bytes: b"third".to_vec(),
            },
            string_slot,
            literal,
        ),
        row(
            ROp::AggregateConstruct {
                aggregate,
                fields: vec![string_slot],
            },
            payload,
            formation,
        ),
        row(
            ROp::HeapAllocate {
                owner: inner,
                payload,
            },
            allocated,
            formation,
        ),
        row(ROp::Alias { source: allocated }, owner, formation),
    ];
    assert!(birth.matches(&rows, &body.slots, 0, 4, owner, peers));
    for (index, op) in [
        (
            1,
            ROp::StringLiteral {
                string,
                bytes: b"wrong".to_vec(),
            },
        ),
        (
            2,
            ROp::AggregateConstruct {
                aggregate,
                fields: vec![wrong_string],
            },
        ),
        (
            3,
            ROp::HeapAllocate {
                owner: inner,
                payload: wrong_payload,
            },
        ),
        (4, ROp::Alias { source: previous }),
    ] {
        let mut changed = rows.clone();
        changed[index].op = op;
        assert!(!birth.matches(&changed, &body.slots, 0, 4, owner, peers));
    }
    let mut changed = rows.clone();
    changed.push(RStmt {
        op: ROp::Drop { owner: string_slot },
        results: vec![],
        span: formation,
        loop_tag: None,
        fresh_loop_tag: None,
        loan_tag: None,
    });
    assert!(!birth.matches(&changed, &body.slots, 0, 4, owner, peers));

    // Separate normal-SSA validity control: ordinary SSA verifies both
    // same-type byte replacement and a swap between two live String
    // payloads defined before either aggregate. Neither establishes
    // source formation identity for the private third-column planner.
    let origin = Origin::Source(formation);
    let f = m
        .add_function("typed_payloads_only", vec![], origin.clone())
        .unwrap();
    let f = m.function_mut(f).unwrap();
    let entry = f.add_block(vec![], origin.clone()).unwrap();
    let mut values = Vec::new();
    let mut lits = Vec::new();
    for bytes in [b"peer".as_slice(), b"third".as_slice()] {
        let (instruction, results) = f
            .append_instruction(
                entry,
                Operation::StringLiteral {
                    string,
                    bytes: bytes.to_vec(),
                },
                vec![EntityType::Value(string)],
                Origin::Source(literal),
            )
            .unwrap();
        let [EntityId::Value(value)] = results.as_slice() else {
            panic!("one actual string")
        };
        values.push(*value);
        lits.push(instruction);
    }
    let mut aggregates = Vec::new();
    for value in values.iter().copied() {
        let (instruction, results) = f
            .append_instruction(
                entry,
                Operation::AggregateConstruct {
                    aggregate,
                    fields: vec![value],
                },
                vec![EntityType::Value(aggregate)],
                origin.clone(),
            )
            .unwrap();
        let [EntityId::Value(payload)] = results.as_slice() else {
            panic!("one actual payload")
        };
        aggregates.push(instruction);
        let (_, results) = f
            .append_instruction(
                entry,
                Operation::HeapAllocate {
                    owner: inner,
                    payload: *payload,
                },
                vec![EntityType::Value(inner)],
                origin.clone(),
            )
            .unwrap();
        let [EntityId::Value(owner)] = results.as_slice() else {
            panic!("one actual owner")
        };
        f.append_instruction(
            entry,
            Operation::Drop { owner: *owner },
            vec![],
            origin.clone(),
        )
        .unwrap();
    }
    f.set_terminator(entry, TerminatorKind::Return { values: vec![] }, origin)
        .unwrap();
    verify_program(&program).unwrap();
    let change = |program: &mut Program, id: crate::ssa::model::InstructionId, operation| {
        let module = program.module_mut(module).unwrap();
        let function = module.function_mut(id.function()).unwrap();
        function
            .instructions
            .iter_mut()
            .find(|row| row.id == id)
            .unwrap()
            .operation = operation;
    };
    change(
        &mut program,
        lits[1],
        Operation::StringLiteral {
            string,
            bytes: b"wrong".to_vec(),
        },
    );
    verify_program(&program).unwrap();
    change(
        &mut program,
        lits[1],
        Operation::StringLiteral {
            string,
            bytes: b"third".to_vec(),
        },
    );
    change(
        &mut program,
        aggregates[0],
        Operation::AggregateConstruct {
            aggregate,
            fields: vec![values[1]],
        },
    );
    change(
        &mut program,
        aggregates[1],
        Operation::AggregateConstruct {
            aggregate,
            fields: vec![values[0]],
        },
    );
    verify_program(&program).unwrap();
}
