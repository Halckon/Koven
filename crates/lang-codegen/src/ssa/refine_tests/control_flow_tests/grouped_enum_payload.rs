//! Exact SPEC-1424 follow-up: a group preserves the same narrowed enum read.
use super::*;
use crate::ssa::{
    model::{
        ComparisonOperator, Definition, Edge, EntityId, Function, Instruction, Operation, Origin,
        PlaceAccess, ScalarConstant,
    },
    refine_subset_tests::from_same_producer,
};
use crate::{
    llvm::render_verified_program_with_entry_plan, native::owned_unit_process_program,
    ssa::unit_lower::compatibility_census::canonical_std_graph::register_standard,
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    ownership_checking::owned_compilation_unit_view,
    type_checking::{check_compilation_unit_types, complete_compilation_unit_types},
};
use std::collections::BTreeSet;

const ORIGINAL: &str = include_str!("grouped_enum_payload.ko.in");

#[test]
fn grouped_enum_payload_uses_the_actual_narrowed_name_in_refine() {
    assert_eq!(ORIGINAL.len(), 144);
    for source in [
        ORIGINAL.to_owned(),
        ORIGINAL.replace("(x).b", "x.b"),
        ORIGINAL.replace("(x).b", "((x)).b"),
    ] {
        for (root, path, text) in [
            ("single", "main.ko", source.clone()),
            ("src", "app/Main.ko", format!("package app\n{source}")),
        ] {
            let mut sources = SourceMap::new();
            let id = sources.add_source(path, text.as_str()).unwrap();
            let mut descriptors = vec![UnitSourceDescriptor::new(root, path, id)];
            let (mut name_environment, mut type_environment) = standard_environments();
            // The raw original also contains a composed scalar Display conversion.
            // Use the same authorized Std graph as the real CLI, not the reduced
            // synthetic environment of standalone scalar-unit tests.
            register_standard(
                &mut sources,
                &mut descriptors,
                &mut name_environment,
                &mut type_environment,
            );
            let snapshot = analyze_unit_names(sources, descriptors, name_environment).unwrap();
            let names = snapshot.validated_names().expect("actual names");
            let sources = snapshot.sources();
            let inputs = snapshot.inputs();
            let [input] = inputs
                .iter()
                .filter(|input| input.source_id() == id)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one original authored source")
            };
            assert_eq!(input.root_identity(), Some(root));
            assert_eq!(input.logical_path(), Some(path));
            assert_eq!(sources.source_text(id), Ok(text.as_str()));
            let file = input.parsed();
            let source_unit = names
                .names()
                .index()
                .source_units()
                .iter()
                .find(|unit| unit.source_id() == id)
                .unwrap()
                .id();
            let raw = check_compilation_unit_types(sources, &inputs, names, &type_environment)
                .expect("actual types");
            assert!(raw.diagnostics().is_empty(), "{:?}", raw.diagnostics());
            complete_compilation_unit_types(sources, &inputs, names, &type_environment, &raw)
                .expect("complete actual types");
            let (typed, owned) =
                analyze_basic_unit_ownership(sources, &inputs, names, &type_environment, raw)
                    .unwrap()
                    .into_result()
                    .expect("actual ordinary ownership");
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
            let owned = owned.validate().expect("actual validated ownership");
            let typed_product = typed.types();
            let display_source = names
                .names()
                .builtin_display_source()
                .expect("real authorized Display source");
            assert_ne!(display_source, id);
            assert_eq!(
                sources.source_text(display_source),
                Ok(include_str!(
                    "../../../../../lang-std/koven/core/display.ko"
                )),
            );
            let unique_expression = |expected: &str| {
                let [expression] = file
                    .ast()
                    .expressions()
                    .iter()
                    .filter_map(|(expression, node)| {
                        (sources.slice(node.span()).ok() == Some(expected)).then_some(
                            lang_frontend::type_checking::UnitExpressionId::new(
                                source_unit,
                                expression,
                            ),
                        )
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one exact authored expression {expected}")
                };
                expression
            };
            let read_call_id = unique_expression("read(E.B(42))");
            let conversion_id = unique_expression("read(E.B(42)).toString()");
            let output_id = unique_expression("println(read(E.B(42)).toString())");
            let conversion = typed_product
                .call(conversion_id)
                .expect("real display call");
            assert!(conversion.is_display_requirement());
            assert_eq!(
                conversion.receiver().unwrap().origin(),
                lang_frontend::type_checking::UnitCallReceiverOrigin::Expression(read_call_id),
            );
            let output = typed_product.call(output_id).expect("real output call");
            assert!(output.prints_line());
            let [argument] = output.arguments() else {
                panic!("only the real display result is printed")
            };
            assert_eq!(
                argument.mode(),
                lang_frontend::type_checking::ParameterMode::Borrow
            );
            assert_eq!(argument.argument_index(), 0);
            assert_eq!(argument.parameter_index(), 0);
            let authored = output.source_arguments(file).unwrap();
            assert_eq!(authored.len(), 1);
            assert_eq!(
                authored[argument.argument_index()].value,
                conversion_id.expression(),
            );

            let [projection] = typed_product
                .aggregate_projections()
                .iter()
                .filter(|row| row.expression().source_unit() == source_unit)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored payload");
            };
            let lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) =
                projection.receiver()
            else {
                panic!("explicit receiver");
            };
            assert_eq!(receiver.source_unit(), source_unit);
            let nodes = file.ast().expressions();
            let outer = nodes.get(receiver.expression()).unwrap();
            let expected = if source.contains("((x)).b") {
                "((x))"
            } else if source.contains("(x).b") {
                "(x)"
            } else {
                "x"
            };
            assert_eq!(sources.slice(outer.span()), Ok(expected));
            let mut receiver = receiver;
            let mut group_count = 0;
            while let lang_frontend::parser::Expression::Group { expression: inner } =
                nodes.get(receiver.expression()).unwrap().payload()
            {
                let inner =
                    lang_frontend::type_checking::UnitExpressionId::new(source_unit, *inner);
                assert_eq!(
                    typed_product.expression_type(receiver),
                    typed_product.expression_type(inner)
                );
                receiver = inner;
                group_count += 1;
            }
            assert_eq!(
                group_count,
                expected.bytes().filter(|byte| *byte == b'(').count()
            );
            assert_eq!(
                sources.slice(nodes.get(receiver.expression()).unwrap().span()),
                Ok("x")
            );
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
            let view = owned_compilation_unit_view(
                sources,
                &inputs,
                names,
                &type_environment,
                &typed,
                &owned,
            )
            .expect("same ordinary Unit");
            let (result, routed) = super::super::super::refine::observe_routing(|| {
                owned_unit_process_program(&view, main.id().into())
            });
            let (program, entry) = result.expect("actual legal payload and output lower");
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
            assert_eq!(
                routed.iter().filter(|name| *name == &function.name).count(),
                1,
                "exact authored read route: {routed:?}"
            );
            check_physical_payload(function, projection_span);
            let main_span = file.ast().items().get(main.root()).unwrap().span();
            let [entry_function] = program
                .modules
                .iter()
                .flat_map(|module| &module.functions)
                .filter(|function| {
                    function.id() == entry.function()
                        && function.origin == Origin::Source(main_span)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact authored main entry")
            };
            check_physical_output(
                entry_function,
                function.id(),
                nodes.get(read_call_id.expression()).unwrap().span(),
                nodes.get(conversion_id.expression()).unwrap().span(),
                nodes.get(output_id.expression()).unwrap().span(),
            );
            crate::ssa::verify::verify_program(&program).expect("verify actual SSA");
            render_verified_program_with_entry_plan(&program, entry)
                .expect("render actual verified LLVM");
        }
    }
}

fn check_physical_output(
    main: &Function,
    read: crate::ssa::model::FunctionId,
    read_span: lang_frontend::source::Span,
    conversion_span: lang_frontend::source::Span,
    output_span: lang_frontend::source::Span,
) {
    let call = single_operation(
        main,
        |op| matches!(op, Operation::DirectCall { callee, receiver: None, .. } if *callee == read),
    );
    assert_eq!(call.origin, Origin::Source(read_span));
    let EntityId::Value(called) = result(call) else {
        panic!("read returns one actual Int");
    };
    let conversion = single_operation(main, |op| {
        matches!(op, Operation::StringFromScalar { scalar }
            if from_same_producer(main, EntityId::Value(*scalar), EntityId::Value(called)))
    });
    assert_eq!(conversion.origin, Origin::Source(conversion_span));
    let EntityId::Value(string) = result(conversion) else {
        panic!("conversion returns one owned String");
    };
    let place = single_operation(main, |op| *op == Operation::RootPlace { owner: string });
    let EntityId::Place(place) = result(place) else {
        panic!("converted String root place");
    };
    let borrow = single_operation(main, |op| {
        *op == Operation::BorrowBegin {
            place,
            kind: crate::ssa::model::LoanKind::Shared,
        }
    });
    let EntityId::Loan(loan) = result(borrow) else {
        panic!("actual output loan");
    };
    let print = single_operation(main, |op| *op == Operation::PrintString { value: loan });
    assert_eq!(print.origin, Origin::Source(output_span));
    let end = single_operation(main, |op| *op == Operation::BorrowEnd { loan });
    let drop = single_operation(main, |op| *op == Operation::Drop { owner: string });
    let rows = [call, conversion, borrow, print, end, drop];
    let block = main.block(call.block).unwrap();
    let ordinals: Vec<_> = rows
        .iter()
        .map(|row| {
            assert_eq!(row.block, block.id);
            block
                .instructions
                .iter()
                .position(|id| *id == row.id)
                .unwrap()
        })
        .collect();
    assert!(
        ordinals.windows(2).all(|pair| pair[0] < pair[1]),
        "actual read→conversion→loan→print→end→drop"
    );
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

#[test]
fn grouped_nullable_copyable_enum_payload_reads_after_type_test() {
    let source = r#"
enum class E { A(b: Int), Empty }
fun pos(x: E?): Int {
    if (x is E.A) {
        return (x).b
    }
    return 0
}
fun neg(x: E?): Int {
    if (x !is E.A) { return 0 }
    return ((x)).b
}
fun main() {
    println("${pos(E.A(11))},${pos(E.Empty)},${pos(null)},${neg(E.A(37))},${neg(null)}")
}
"#;
    assert_eq!(
        crate::ssa::refine_tests::run(source),
        ("11,0,0,37,0\n".to_owned(), Some(0))
    );
}
