//! Exact SPEC-1424 follow-up: a group preserves the same narrowed enum read.
use super::*;
use crate::ssa::{
    model::{
        ComparisonOperator, Definition, Edge, EntityId, Function, Instruction, Operation, Origin,
        PlaceAccess, ScalarConstant,
    },
    refine_subset_tests::from_same_producer,
};
use std::collections::BTreeSet;

const ORIGINAL: &str = include_str!("grouped_enum_payload.ko.in");

#[test]
fn grouped_enum_payload_uses_the_actual_narrowed_name_in_refine() {
    assert_eq!(ORIGINAL.len(), 144);
    for source in [ORIGINAL.to_owned(), ORIGINAL.replace("(x).b", "x.b")] {
        for (root, path, text) in [
            ("single", "main.ko", source.clone()),
            ("src", "app/Main.ko", format!("package app\n{source}")),
        ] {
            let mut sources = SourceMap::new();
            let (id, file) = parsed(&mut sources, path, &text);
            let inputs = [SourceUnitInput::new(root, path, id, &file)];
            let (name_environment, type_environment) = standard_environments();
            let (names, typed, owned) =
                analyze(&sources, &inputs, &name_environment, &type_environment);
            let typed_product = typed.types();
            let [projection] = typed_product.aggregate_projections() else {
                panic!("one authored payload");
            };
            let lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) =
                projection.receiver()
            else {
                panic!("explicit receiver");
            };
            let source_unit = names
                .names()
                .index()
                .source_units()
                .iter()
                .find(|unit| unit.source_id() == id)
                .unwrap()
                .id();
            assert_eq!(receiver.source_unit(), source_unit);
            let nodes = file.ast().expressions();
            let outer = nodes.get(receiver.expression()).unwrap();
            let expected = if source.contains("(x).b") { "(x)" } else { "x" };
            assert_eq!(sources.slice(outer.span()), Ok(expected));
            if let lang_frontend::parser::Expression::Group { expression: inner } = outer.payload()
            {
                let inner =
                    lang_frontend::type_checking::UnitExpressionId::new(source_unit, *inner);
                assert_eq!(
                    typed_product.expression_type(receiver),
                    typed_product.expression_type(inner)
                );
            }
            let [main] = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|row| row.name() == "main" && row.name_span().source_id() == id)
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique main")
            };
            let (result, routed) = super::super::super::refine::observe_routing(|| {
                lower_scalar_unit_with_entry(
                    &sources,
                    &inputs,
                    &names,
                    &type_environment,
                    &typed,
                    &owned,
                    main.id(),
                )
            });
            let (program, entry) = result.expect("actual legal payload lowers");
            assert!(
                routed.iter().any(|name| name.contains(".read.")),
                "{routed:?}"
            );
            let [read] = names
                .names()
                .index()
                .declarations()
                .iter()
                .filter(|row| row.name() == "read" && row.name_span().source_id() == id)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored read function")
            };
            let read_span = file.ast().items().get(read.root()).unwrap().span();
            let [function] = program
                .modules
                .iter()
                .flat_map(|module| &module.functions)
                .filter(|function| function.origin == Origin::Source(read_span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact lowered read function")
            };
            let projection_span = nodes
                .get(projection.expression().expression())
                .unwrap()
                .span();
            check_physical_payload(function, projection_span);
            crate::ssa::verify::verify_program(&program).expect("verify actual SSA");
            crate::llvm::render_verified_program_with_entry(&program, entry)
                .expect("render actual verified LLVM");
        }
    }
}

fn single_operation(function: &Function, predicate: impl Fn(&Operation) -> bool) -> &Instruction {
    let [instruction] = function
        .instructions
        .iter()
        .filter(|instruction| predicate(&instruction.operation))
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected one exact physical operation")
    };
    instruction
}

fn result(instruction: &Instruction) -> EntityId {
    let [id] = instruction.results.as_slice() else {
        panic!("one physical result")
    };
    *id
}

// The two reads may be separate ReadLoan operations if the parameter is
// borrowed, or the same SSA value if the Copyable ABI passes it by value.
fn from_formal(
    function: &Function,
    actual: EntityId,
    formal: EntityId,
    visited: &mut BTreeSet<EntityId>,
) -> bool {
    if from_same_producer(function, actual, formal) {
        return true;
    }
    if !visited.insert(actual) {
        return false;
    }
    function.instructions.iter().any(|instruction| {
        let upstream = match instruction.operation {
            Operation::Read {
                source: PlaceAccess::Loan(loan),
            } => EntityId::Loan(loan),
            Operation::Copy { source } => EntityId::Value(source),
            _ => return false,
        };
        instruction.results.iter().any(|&candidate| {
            from_same_producer(function, actual, candidate)
                && from_formal(function, upstream, formal, visited)
        })
    })
}

fn check_physical_payload(function: &Function, projection_span: lang_frontend::source::Span) {
    let [formal] = function
        .block(function.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("single original x parameter")
    };
    let discriminator = single_operation(function, |op| {
        matches!(op, Operation::TaggedDiscriminant { .. })
    });
    let Operation::TaggedDiscriminant { owner: tested } = discriminator.operation else {
        unreachable!()
    };
    let one = single_operation(function, |op| {
        *op == Operation::Constant(ScalarConstant::Integer(1))
    });
    let EntityId::Value(tag) = result(discriminator) else {
        panic!("discriminator value")
    };
    let EntityId::Value(expected) = result(one) else {
        panic!("expected B tag")
    };
    let condition = single_operation(function, |op| {
        *op == Operation::Compare {
            operator: ComparisonOperator::Equal,
            left: tag,
            right: expected,
        }
    });
    let EntityId::Value(test) = result(condition) else {
        panic!("actual Boolean comparison")
    };
    let [(when_true, when_false)] = function
        .blocks
        .iter()
        .filter_map(|block| match &block.terminator.as_ref()?.kind {
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } if *condition == test => Some((when_true, when_false)),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual positive B selector")
    };
    assert_ne!(when_true.target, when_false.target);

    let payload = single_operation(function, |op| {
        matches!(op, Operation::TaggedPayloadPlace { .. })
    });
    let Operation::TaggedPayloadPlace { owner, variant: 1 } = payload.operation else {
        panic!("only B tag payload may be projected")
    };
    assert!(from_formal(
        function,
        EntityId::Value(tested),
        *formal,
        &mut BTreeSet::new()
    ));
    assert!(from_formal(
        function,
        EntityId::Value(owner),
        *formal,
        &mut BTreeSet::new()
    ));
    let EntityId::Place(base) = result(payload) else {
        panic!("B payload place")
    };
    let field = single_operation(function, |op| {
        *op == Operation::FieldPlace { base, field: 0 }
    });
    let EntityId::Place(place) = result(field) else {
        panic!("actual field zero")
    };
    let read = single_operation(function, |op| {
        *op == Operation::Read {
            source: PlaceAccess::Place(place),
        }
    });
    for instruction in [payload, field, read] {
        assert_eq!(instruction.origin, Origin::Source(projection_span));
    }
    let EntityId::Value(copied) = result(read) else {
        panic!("copied Int payload")
    };
    let zero = single_operation(function, |op| {
        *op == Operation::Constant(ScalarConstant::Integer(0))
    });
    let zero = result(zero);

    // This source has two explicit terminal returns. Follow the actual CFG,
    // including any mechanical unconditional forwarding blocks/parameters.
    // A polarity swap, a wrong source, an extra payload read or a missing
    // physical read cannot satisfy these path-specific assertions.
    let chain = [payload.id, field.id, read.id];
    for (edge, expected_payload) in [(when_true, true), (when_false, false)] {
        let mut edge = edge;
        let mut incoming: Vec<&Edge> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut observed = Vec::new();
        let returned = loop {
            assert!(seen.insert(edge.target), "acyclic source return");
            incoming.push(edge);
            let block = function.block(edge.target).unwrap();
            observed.extend(
                block
                    .instructions
                    .iter()
                    .copied()
                    .filter(|id| chain.contains(id)),
            );
            match &block.terminator.as_ref().unwrap().kind {
                TerminatorKind::Branch(next) => edge = next,
                TerminatorKind::Return { values } => {
                    let [returned] = values.as_slice() else {
                        panic!("one returned Int")
                    };
                    break EntityId::Value(*returned);
                }
                _ => panic!("only the declared terminal return may be reached"),
            }
        };
        if expected_payload {
            assert_eq!(
                observed, chain,
                "true B edge reads exact case then field once"
            );
        } else {
            assert!(observed.is_empty(), "false edge cannot read any payload");
        }
        let expected = if expected_payload {
            EntityId::Value(copied)
        } else {
            zero
        };
        assert_eq!(path_value(function, returned, &incoming), expected);
    }
}

fn path_value(function: &Function, mut value: EntityId, incoming: &[&Edge]) -> EntityId {
    let mut seen = BTreeSet::new();
    loop {
        assert!(seen.insert(value), "acyclic source value");
        match function.entity(value).unwrap().definition {
            Definition::BlockParameter { block, index } => {
                let Some(edge) = incoming.iter().find(|edge| edge.target == block) else {
                    return value;
                };
                value = edge.arguments[index];
            }
            Definition::InstructionResult { instruction, .. } => {
                match function.instruction(instruction).unwrap().operation {
                    Operation::Copy { source } => value = EntityId::Value(source),
                    _ => return value,
                }
            }
        }
    }
}
