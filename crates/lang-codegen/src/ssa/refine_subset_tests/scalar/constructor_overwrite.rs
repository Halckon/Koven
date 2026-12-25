//! Natural Refine route for a fresh, proven empty construction replacing a nullable root.
use super::{MIXED_NULLABLE_REPLACEMENT_SOURCE, observe_routing};

// Follow the actual non-null branch, including any linear selector bridges.
// If SSA carries the subject through a parameter, follow that same operand.
fn assert_old_drops_before_fresh_construction<'a>(
    function: &'a crate::ssa::model::Function,
    mut edge: &'a crate::ssa::model::Edge,
    old: crate::ssa::model::ValueId,
    allocation: crate::ssa::model::InstructionId,
) {
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};
    let mut owner = EntityId::Value(old);
    let mut drops = 0;
    let mut seen = std::collections::BTreeSet::new();
    loop {
        assert!(seen.insert(edge.target), "construction path is finite");
        let block = function.block(edge.target).unwrap();
        if let Some(index) = edge.arguments.iter().position(|value| *value == owner) {
            owner = block.parameters[index];
        }
        for &instruction in &block.instructions {
            if instruction == allocation {
                assert_eq!(
                    drops, 1,
                    "the original owner retires exactly once before allocating"
                );
                return;
            }
            if matches!(function.instruction(instruction).unwrap().operation,
                Operation::Drop { owner: value } if EntityId::Value(value) == owner)
            {
                drops += 1;
            }
        }
        let Some(terminator) = &block.terminator else {
            panic!("missing continuing edge")
        };
        let TerminatorKind::Branch(next) = &terminator.kind else {
            panic!("must reach actual allocation through linear non-null arm");
        };
        edge = next;
    }
}

#[test]
fn mixed_nullable_constructor_overwrite_refines_with_map_rc_and_size() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::ownership_checking::{ConstructionRootKind, UnitDropPoint, UnitDropTarget};
    let source = MIXED_NULLABLE_REPLACEMENT_SOURCE.replace("x = replacement", "x = Node()");
    assert_ne!(source, MIXED_NULLABLE_REPLACEMENT_SOURCE);
    let unit = UnitSource::analyze("mixed-constructor-overwrite.ko", &source).unwrap();
    let [when] = unit.ownership().nullable_whens() else {
        panic!("one when plan")
    };
    let descriptor = when.descriptor();
    let root = descriptor.stable_symbol().unwrap();
    let constructors = unit.ownership().construction_plans();
    let rhs = constructors
        .iter()
        .find(|plan| {
            let node = unit
                .parsed()
                .ast()
                .expressions()
                .get(plan.construction().expression())
                .unwrap();
            node.span().start() == source.find("x = Node()").unwrap() + "x = ".len()
        })
        .expect("independent RHS construction");
    assert_eq!(
        rhs.root_obligation().unwrap().kind(),
        ConstructionRootKind::HeapOwner
    );
    assert!(rhs.terminating_operand().is_none());
    assert!(
        unit.ownership().drops().iter().any(|fact| {
            fact.point() == UnitDropPoint::AfterExpression(descriptor.subject())
                && fact.target() == UnitDropTarget::Named(root)
        }),
        "the old root must have an actual pre-RHS retirement fact"
    );
    let (result, routes) = super::super::routing::routes_from_entry(&source, "main");
    let program = result.expect("ordinary mixed source lowers");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.starts_with("koven.p.f.d"))
        .unwrap();
    assert!(routes.contains(&function.name), "{routes:?}");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let output =
        crate::native_tests::emit_link_and_run("mixed-constructor-overwrite.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(
        &output,
        b"map-empty\nlist-two\nnode\nmap-empty\nlist-two\nnode\nmap-empty\nlist-two\n",
    );
}

#[test]
fn empty_constructor_overwrite_retires_the_old_owner_before_building_the_new_one() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{Operation, TerminatorKind},
    };
    use lang_frontend::name_resolution::SymbolKind;
    let source = OVERWRITE_SOURCE;
    let (root, root_routes) = super::super::routing::routes_from_entry(source, "main");
    let unit = UnitSource::analyze("empty-constructor-overwrite.ko", source).unwrap();
    let (memory, memory_routes) =
        observe_routing(|| unit.lower_entry(unit.declaration("main", SymbolKind::Function)));
    let (memory, entry) = memory.unwrap();
    let root = root.unwrap();
    for (program, routes) in [(&root, root_routes), (&memory, memory_routes)] {
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        let (test, old) = function
            .instructions
            .iter()
            .find_map(|i| match i.operation {
                Operation::NullableIsNull { owner } => Some((i, owner)),
                _ => None,
            })
            .unwrap();
        let allocation = function
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::HeapAllocate { .. }))
            .collect::<Vec<_>>();
        let [allocation] = allocation.as_slice() else {
            panic!("one new owner allocation")
        };
        let tested = function.block(test.block).unwrap();
        let TerminatorKind::Conditional { when_false, .. } =
            &tested.terminator.as_ref().unwrap().kind
        else {
            panic!("tag test must branch");
        };
        assert_old_drops_before_fresh_construction(function, when_false, old, allocation.id);
        crate::ssa::verify::verify_program(program).unwrap();
        crate::llvm::render_verified_program(program).unwrap();
    }
    let llvm = crate::llvm::render_verified_program_with_entry(&memory, entry).unwrap();
    assert_success(
        &run_counted_allocations_in_order(&llvm, &[0, 1]),
        b"fresh\nskip\n",
    );
}

const OVERWRITE_SOURCE: &str = r#"
class Node {}
fun observe(value: Node): Unit { println("fresh") }
fun f(own input: Node?): Unit {
    var x = input
    when (x) {
        null -> { println("skip") }
        else -> {
            x = Node()
            if (x != null) { observe(x) }
        }
    }
}
fun main(): Unit { f(Node()); f(null) }
"#;

#[test]
fn ordinary_factory_overwrite_refines_with_exact_old_owner_frontier() {
    let effectful = OVERWRITE_SOURCE
        .replace(
            "fun observe",
            "fun make(): Node { println(\"rhs\"); return Node() }\nfun observe",
        )
        .replace("x = Node()", "x = make()");
    for rooted in [false, true] {
        assert_effectful_overwrite(&effectful, rooted, "make()", None);
    }
}

#[test]
fn ordinary_factory_literal_overwrite_preserves_real_old_and_fresh_owners() {
    let source = OVERWRITE_SOURCE
        .replace(
            "fun observe",
            "fun make(own n: Int): Node { if (n == 7) { println(\"rhs\") }; return Node() }\nfun observe",
        )
        .replace("x = Node()", "x = make(7)");
    for rooted in [false, true] {
        assert_effectful_overwrite(&source, rooted, "make(7)", Some(7));
    }
}

#[test]
fn ordinary_factory_safe_int_add_preserves_checked_rhs_and_distinct_owners() {
    let source = OVERWRITE_SOURCE
        .replace(
            "fun observe",
            "fun make(own n: Int): Node { if (n == 7) { println(\"rhs\") }; return Node() }\nfun observe",
        )
        .replace("x = Node()", "x = make(3 + 4)");
    let overflow = source.replace("3 + 4", "2147483647 + 1");
    assert_ne!(overflow, source);
    for rooted in [false, true] {
        assert_effectful_overwrite(&source, rooted, "make(3 + 4)", Some(7));
        assert_computed_factory_route(&overflow, rooted, None);
    }
}

#[test]
fn ordinary_factory_checked_entry_scalar_preserves_success_abi_and_owner_frontier() {
    let source = OVERWRITE_SOURCE
        .replace(
            "fun f(own input: Node?)",
            "fun f(own input: Node?, own n: Int)",
        )
        .replace(
            "fun observe",
            r#"fun make(own n: Int): Node { if (n == 7) { println("rhs") }; return Node() }
fun observe"#,
        )
        .replace("x = Node()", "x = make(n + 4)")
        .replace("f(Node()); f(null)", "f(Node(), 3); f(null, 2147483647)");
    for rooted in [false, true] {
        assert_effectful_overwrite(&source, rooted, "make(n + 4)", Some(7));
    }
}

#[test]
fn ordinary_factory_producer_add_preserves_evaluation_and_owner_frontier() {
    let source = OVERWRITE_SOURCE
        .replace(
            "fun observe",
            r#"fun three(): Int { println("operand"); return 3 }
fun make(own n: Int): Node { if (n == 7) { println("rhs") }; return Node() }
fun observe"#,
        )
        .replace("x = Node()", "x = make(three() + 4)");
    let dynamic_overflow = source.replace("return 3 }", "return 2147483647 }");
    let value_input = source
        .replace("fun three(): Int", "fun three(own input: Int): Int")
        .replace("return 3 }", "return input }")
        .replace("three() + 4", "three(3) + 4");
    assert_ne!(dynamic_overflow, source);
    let nested_input = value_input
        .replace(
            "fun three(",
            r#"fun pick(): Int { println("pick"); return 3 }
fun three("#,
        )
        .replace("three(3) + 4", "three(pick()) + 4");
    assert_ne!(value_input, source);
    assert_ne!(nested_input, value_input);
    let deeper_input = nested_input
        .replace("fun pick(): Int", "fun pick(own value: Int): Int")
        .replace(
            "println(\"pick\"); return 3",
            "println(\"pick\"); return value",
        )
        .replace("three(pick())", "three(pick(3))");
    assert_ne!(deeper_input, nested_input);
    // Retain the next depth boundary; do not infer a recursive call-chain proof.
    let third_producer = deeper_input
        .replace("fun pick(", "fun seed(): Int = 3\nfun pick(")
        .replace("pick(3)", "pick(seed())");
    assert_ne!(third_producer, deeper_input);
    for rooted in [false, true] {
        assert_effectful_overwrite(&source, rooted, "make(three() + 4)", Some(7));
        // Verify both emitted edges without executing process Abort locally.
        assert_computed_factory_route(&dynamic_overflow, rooted, Some(("three()", true)));
        assert_effectful_overwrite(&value_input, rooted, "make(three(3) + 4)", Some(7));
        assert_computed_factory_route(&nested_input, rooted, Some(("three(pick())", true)));
        assert_effectful_overwrite(&nested_input, rooted, "make(three(pick()) + 4)", Some(7));
        assert_computed_factory_route(&deeper_input, rooted, Some(("three(pick(3))", true)));
        assert_effectful_overwrite(&deeper_input, rooted, "make(three(pick(3)) + 4)", Some(7));
        assert_computed_factory_route(
            &third_producer,
            rooted,
            Some(("three(pick(seed()))", false)),
        );
    }
}

fn assert_computed_factory_route(source: &str, rooted: bool, producer: Option<(&str, bool)>) {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{
                CheckedArithmeticOperator, EntityId, Operation, ScalarConstant, TerminatorKind,
            },
            verify::verify_program,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;
    let unit = if rooted {
        UnitSource::analyze_rooted("computed-overwrite.ko", source)
    } else {
        UnitSource::analyze("computed-overwrite.ko", source)
    }
    .expect("computed factory remains legal");
    let (lowered, routes) =
        observe_routing(|| unit.lower_entry(unit.declaration("main", SymbolKind::Function)));
    let (program, entry) = lowered.expect("computed factory remains supported");
    let f = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    assert_eq!(
        routes.contains(&f.name),
        producer.is_some_and(|(_, refine)| refine),
        "{routes:?}"
    );
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let Some((producer_text, _)) = producer else {
        return;
    };
    // Distinguish the current routing gap from a type, ABI, ownership, or
    // checked-arithmetic gap. The real producer's value reaches the checked
    // addition; only the successful result may be delivered to the factory.
    let exact_call = |source_text: &str| {
        let rows = f
            .instructions
            .iter()
            .filter(|row| {
                matches!(row.operation, Operation::DirectCall { receiver: None, .. })
                    && unit.sources().slice(row.origin.span()).unwrap() == source_text
            })
            .collect::<Vec<_>>();
        let [row] = rows.as_slice() else {
            panic!("one actual direct call for {source_text}");
        };
        *row
    };
    let producer = exact_call(producer_text);
    if producer_text == "three(pick())" {
        let Operation::DirectCall { arguments, .. } = &producer.operation else {
            unreachable!();
        };
        let [operand @ EntityId::Value(_)] = arguments.as_slice() else {
            panic!("real nested producer Value input");
        };
        assert_eq!(
            unique_incoming_value_definition(f, *operand).id,
            exact_call("pick()").id
        );
    }
    let factory = exact_call(&format!("make({producer_text} + 4)"));
    let Operation::DirectCall {
        callee, arguments, ..
    } = &factory.operation
    else {
        unreachable!();
    };
    let [argument @ EntityId::Value(_)] = arguments.as_slice() else {
        panic!("one physical ABI Value argument");
    };
    let definition = unique_incoming_value_definition(f, *argument);
    let Operation::CheckedArithmetic {
        operator: CheckedArithmeticOperator::Add,
        left,
        right,
    } = definition.operation
    else {
        panic!("actual factory operand must come from checked Add");
    };
    let expected_producer = unique_incoming_value_definition(f, EntityId::Value(left));
    assert_eq!(expected_producer.id, producer.id);
    assert_eq!(
        unique_incoming_value_definition(f, EntityId::Value(right)).operation,
        Operation::Constant(ScalarConstant::Integer(4)),
    );
    let [_, EntityId::Value(failed)] = definition.results.as_slice() else {
        panic!("checked Add supplies its actual failure flag");
    };
    let branch = f
        .block(definition.block)
        .unwrap()
        .terminator
        .as_ref()
        .unwrap();
    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &branch.kind
    else {
        panic!("overflow must branch before calling the factory");
    };
    assert_eq!(condition, failed);
    let failure = f.block(when_true.target).unwrap();
    assert!(
        failure.instructions.is_empty(),
        "Abort must not synthesize cleanup, factory argument delivery, or replacement",
    );
    assert!(matches!(
        failure.terminator.as_ref().unwrap().kind,
        TerminatorKind::Abort,
    ));
    let mut pending = vec![when_false.target];
    let mut visited = std::collections::BTreeSet::new();
    while let Some(id) = pending.pop() {
        if visited.insert(id) {
            pending.extend(
                f.block(id)
                    .unwrap()
                    .terminator
                    .as_ref()
                    .unwrap()
                    .kind
                    .targets(),
            );
        }
    }
    assert!(
        visited.contains(&factory.block),
        "factory reachable only from checked success"
    );
    let module = &program.modules[0];
    let target = module.function(*callee).unwrap();
    let target_entry = target.block(target.entry_block().unwrap()).unwrap();
    assert!(matches!(
        target_entry.parameters.as_slice(),
        [EntityId::Value(_)]
    ));
}

fn assert_effectful_overwrite(source: &str, rooted: bool, rhs_text: &str, value: Option<i128>) {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, Operation, ScalarConstant, TerminatorKind},
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{ConstructionRootKind, UnitDropPoint, UnitDropTarget},
        type_checking::{CallableResultSource, UnitCallTarget, UnitExpressionId},
    };
    let unit = if rooted {
        UnitSource::analyze_rooted("effectful-overwrite.ko", source)
    } else {
        UnitSource::analyze("effectful-overwrite.ko", source)
    }
    .unwrap();
    let (typed, owned) = (unit.types(), unit.ownership());
    if rhs_text == "make(n + 4)" {
        use lang_frontend::type_checking::ParameterMode;
        let caller = unit.declaration("f", SymbolKind::Function);
        let signature = typed
            .signatures()
            .declaration(caller)
            .unwrap()
            .callable()
            .unwrap();
        let [_, scalar] = signature.parameters() else {
            panic!("nullable owner and one scalar entry parameter");
        };
        assert_eq!(
            scalar.mode(),
            ParameterMode::Value,
            "bare `n: Int` is Borrow, not the Value ABI required by this proof",
        );
    }
    let [when] = owned.nullable_whens() else {
        panic!("one real nullable When")
    };
    let descriptor = when.descriptor();
    let root = descriptor.stable_symbol().unwrap();
    let ast = unit.parsed().ast();
    let span = |expression: UnitExpressionId| {
        ast.expressions()
            .get(expression.expression())
            .unwrap()
            .span()
    };
    let source_text = |id| unit.sources().slice(span(id)).unwrap();
    let assignment_text = format!("x = {rhs_text}");
    let assignment = typed
        .assignments()
        .iter()
        .find(|assignment| source_text(assignment.expression()) == assignment_text)
        .unwrap();
    let rhs = assignment.value();
    assert!(assignment.falls_through());
    assert_eq!(assignment.target_type(), descriptor.nullable_type());
    assert_eq!(source_text(rhs), rhs_text);
    let witness = typed.nullable_when_use(assignment.target()).unwrap();
    assert_eq!(witness.symbol(), root);
    assert_eq!(witness.control(), descriptor.expression());
    assert_eq!(witness.entry_index(), 1);
    assert_eq!(
        Some(witness.source_generation()),
        descriptor.source_generation()
    );
    let factory = unit.declaration("make", SymbolKind::Function);
    let call = typed.call(rhs).unwrap();
    assert_eq!(call.target(), UnitCallTarget::Declaration(factory));
    assert_eq!(call.result_source(), CallableResultSource::Owned);
    assert_eq!(call.return_type(), descriptor.inner_type());
    assert!(call.receiver().is_none() && !call.aborts());
    if value.is_some() {
        let [argument] = call.arguments() else {
            panic!("one mapped value argument");
        };
        assert_eq!(argument.parameter_index(), 0);
        assert_eq!(
            argument.mode(),
            lang_frontend::type_checking::ParameterMode::Value
        );
    } else {
        assert!(call.arguments().is_empty());
    }
    let factory_span = unit.declaration_span(factory);
    let construction = owned
        .construction_plans()
        .iter()
        .find(|plan| {
            let constructor_span = span(plan.construction());
            factory_span.start() <= constructor_span.start()
                && constructor_span.end() <= factory_span.end()
                && source_text(plan.construction()) == "Node()"
        })
        .unwrap();
    assert_eq!(
        construction.root_obligation().unwrap().kind(),
        ConstructionRootKind::HeapOwner
    );
    assert!(construction.terminating_operand().is_none() && construction.deliveries().is_empty());

    // The Guide's RHS-first replacement applies only if the old value was not
    // already retired by the checked ASAP rule at the original When subject.
    let old_drops = owned
        .drops()
        .iter()
        .filter(|drop| {
            drop.target() == UnitDropTarget::Named(root)
                && drop.value_origin().start() < span(rhs).start()
        })
        .collect::<Vec<_>>();
    let non_null_drops = old_drops
        .iter()
        .filter_map(|drop| {
            let point = drop.point();
            if point == UnitDropPoint::AfterExpression(descriptor.subject())
                || point
                    == (UnitDropPoint::BranchEntry {
                        control: descriptor.expression(),
                        branch: 1,
                    })
            {
                Some(true)
            } else if point == UnitDropPoint::CallReturn(rhs)
                || point == UnitDropPoint::AfterExpression(rhs)
            {
                Some(false)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let [old_drop_precedes_factory] = non_null_drops.as_slice() else {
        panic!("one source-authorized old release on the non-null path: {old_drops:?}")
    };

    let main = unit.declaration("main", SymbolKind::Function);
    let (retained, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = retained.expect("ordinary nonconstructor call remains legal");
    let [module] = program.modules.as_slice() else {
        panic!("one module")
    };
    let f = module
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    assert!(routes.contains(&f.name), "{routes:?}");
    let factory = module
        .functions
        .iter()
        .find(|f| f.name.contains(".make.d"))
        .unwrap();
    assert_eq!(factory.origin.span(), factory_span);
    let rhs_calls = f
        .instructions
        .iter()
        .filter(
            |i| matches!(i.operation, Operation::DirectCall { callee, .. } if callee == factory.id),
        )
        .collect::<Vec<_>>();
    let [rhs_call] = rhs_calls.as_slice() else {
        panic!("one actual factory call")
    };
    assert_eq!(rhs_call.origin.span(), span(rhs));
    let mut add = None;
    let mut producer_call = None;
    let mut nested_call = None;
    if let Some(expected) = value {
        let Operation::DirectCall {
            receiver: None,
            arguments,
            ..
        } = &rhs_call.operation
        else {
            panic!("one direct factory call");
        };
        let [argument @ EntityId::Value(_)] = arguments.as_slice() else {
            panic!("one physical value operand");
        };
        if matches!(
            rhs_text,
            "make(3 + 4)"
                | "make(n + 4)"
                | "make(three() + 4)"
                | "make(three(3) + 4)"
                | "make(three(pick()) + 4)"
                | "make(three(pick(3)) + 4)"
        ) {
            use crate::ssa::model::CheckedArithmeticOperator;
            let operation = unique_incoming_value_definition(f, *argument);
            let Operation::CheckedArithmetic {
                operator: CheckedArithmeticOperator::Add,
                left,
                right,
            } = operation.operation
            else {
                panic!("real checked Add before the factory");
            };
            assert_eq!(
                unique_incoming_value_definition(f, EntityId::Value(right)).operation,
                Operation::Constant(ScalarConstant::Integer(4)),
            );
            if rhs_text == "make(n + 4)" {
                let entry = f.block(f.entry_block().unwrap()).unwrap();
                let [_, parameter @ EntityId::Value(_)] = entry.parameters.as_slice() else {
                    panic!("second formal slot is the physical Value ABI Int");
                };
                assert_eq!(
                    unique_incoming_value_source(f, EntityId::Value(left)),
                    PhysicalValueSource::Entry(*parameter),
                    "actual Add consumes the caller-provided scalar, not a synthesized constant",
                );
            } else if matches!(
                rhs_text,
                "make(three() + 4)"
                    | "make(three(3) + 4)"
                    | "make(three(pick()) + 4)"
                    | "make(three(pick(3)) + 4)"
            ) {
                let producer =
                    unit.declaration_span(unit.declaration("three", SymbolKind::Function));
                let left_value = unique_incoming_value_definition(f, EntityId::Value(left));
                let Operation::DirectCall {
                    callee,
                    receiver: None,
                    arguments,
                } = &left_value.operation
                else {
                    panic!("actual scalar producer defines the Add operand");
                };
                let source_call = if rhs_text == "make(three(3) + 4)" {
                    let [argument @ EntityId::Value(_)] = arguments.as_slice() else {
                        panic!("producer's actual Value ABI argument");
                    };
                    assert_eq!(
                        unique_incoming_value_definition(f, *argument).operation,
                        Operation::Constant(ScalarConstant::Integer(3)),
                    );
                    "three(3)"
                } else if matches!(
                    rhs_text,
                    "make(three(pick()) + 4)" | "make(three(pick(3)) + 4)"
                ) {
                    let [argument @ EntityId::Value(_)] = arguments.as_slice() else {
                        panic!("nested producer's actual Value ABI input");
                    };
                    let origin = unique_incoming_value_definition(f, *argument);
                    let Operation::DirectCall {
                        callee,
                        receiver: None,
                        arguments,
                    } = &origin.operation
                    else {
                        panic!("actual inner producer feeds the outer Value ABI");
                    };
                    let (nested_text, outer_text) = if rhs_text == "make(three(pick(3)) + 4)" {
                        let [literal @ EntityId::Value(_)] = arguments.as_slice() else {
                            panic!("one real nested Value argument");
                        };
                        assert_eq!(
                            unique_incoming_value_definition(f, *literal).operation,
                            Operation::Constant(ScalarConstant::Integer(3)),
                        );
                        ("pick(3)", "three(pick(3))")
                    } else {
                        assert!(arguments.is_empty());
                        ("pick()", "three(pick())")
                    };
                    assert_eq!(
                        module.function(*callee).unwrap().origin.span(),
                        unit.declaration_span(unit.declaration("pick", SymbolKind::Function))
                    );
                    assert_eq!(
                        unit.sources().slice(origin.origin.span()).unwrap(),
                        nested_text
                    );
                    assert_eq!(f.instructions.iter().filter(|row| {
                        matches!(row.operation, Operation::DirectCall { callee: target, .. } if target == *callee)
                    }).count(), 1);
                    nested_call = Some(origin.id);
                    outer_text
                } else {
                    assert!(arguments.is_empty());
                    "three()"
                };
                assert_eq!(module.function(*callee).unwrap().origin.span(), producer);
                assert_eq!(
                    unit.sources().slice(left_value.origin.span()).unwrap(),
                    source_call
                );
                assert_eq!(f.instructions.iter().filter(|row| {
                    matches!(row.operation, Operation::DirectCall { callee: target, .. } if target == *callee)
                }).count(), 1);
                producer_call = Some(left_value.id);
            } else {
                assert_eq!(
                    unique_incoming_value_definition(f, EntityId::Value(left)).operation,
                    Operation::Constant(ScalarConstant::Integer(3)),
                );
            }
            let [_, EntityId::Value(failed)] = operation.results.as_slice() else {
                panic!("checked addition yields a failure flag");
            };
            add = Some((operation.block, *failed));
        } else {
            assert!(f.instructions.iter().any(|instruction| {
                instruction.results.as_slice() == [*argument]
                    && instruction.operation
                        == Operation::Constant(ScalarConstant::Integer(expected))
            }));
        }
        let factory_entry = factory.block(factory.entry_block().unwrap()).unwrap();
        assert!(matches!(
            factory_entry.parameters.as_slice(),
            [EntityId::Value(_)]
        ));
    }
    let [EntityId::Value(fresh)] = rhs_call.results.as_slice() else {
        panic!("actual produced owner")
    };
    let selects = f
        .blocks
        .iter()
        .filter_map(|block| {
            let term = block.terminator.as_ref()?;
            let TerminatorKind::NullableBranch {
                owner,
                when_null,
                when_non_null,
                ..
            } = &term.kind
            else {
                return None;
            };
            (term.origin.span() == span(descriptor.expression())).then_some((
                *owner,
                when_null,
                when_non_null,
            ))
        })
        .collect::<Vec<_>>();
    let [(source_owner, null_edge, present_edge)] = selects.as_slice() else {
        panic!("original When with actual owner")
    };
    let reaches = |start, target| {
        let mut pending = vec![start];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(block) = pending.pop() {
            if block == target {
                return true;
            }
            if seen.insert(block) {
                pending.extend(
                    f.block(block)
                        .unwrap()
                        .terminator
                        .as_ref()
                        .unwrap()
                        .kind
                        .targets(),
                );
            }
        }
        false
    };
    assert!(!reaches(null_edge.target, rhs_call.block));
    assert!(reaches(present_edge.target, rhs_call.block));

    // Carry only the actual old wrapper along the straight-line present arm.
    let mut old = EntityId::Value(*source_owner);
    let (mut edge, mut seen_rhs, mut seen_drop) = (*present_edge, false, false);
    let mut seen_blocks = std::collections::BTreeSet::new();
    loop {
        assert!(seen_blocks.insert(edge.target));
        let block = f.block(edge.target).unwrap();
        if let Some(slot) = edge.arguments.iter().position(|&argument| argument == old) {
            old = block.parameters[slot];
        }
        for id in &block.instructions {
            let instruction = f.instruction(*id).unwrap();
            if Some(instruction.id) == producer_call || Some(instruction.id) == nested_call {
                assert_eq!(
                    seen_drop, *old_drop_precedes_factory,
                    "observable producer must not move across the proved old owner frontier"
                );
            }
            if instruction.id == rhs_call.id {
                assert_eq!(
                    seen_drop, *old_drop_precedes_factory,
                    "actual old Drop vs actual factory call"
                );
                seen_rhs = true;
            }
            if matches!(instruction.operation, Operation::Drop { owner } if EntityId::Value(owner) == old)
            {
                assert!(!seen_drop, "old owner must not be released twice");
                seen_drop = true;
            }
        }
        if seen_rhs && seen_drop {
            break;
        }
        edge = match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(next) => next,
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } if add == Some((block.id, *condition)) => {
                assert!(!reaches(when_true.target, rhs_call.block));
                assert!(
                    f.block(when_true.target).unwrap().instructions.is_empty(),
                    "ordinary Refine has the same non-unwinding Abort edge",
                );
                assert!(matches!(
                    f.block(when_true.target)
                        .unwrap()
                        .terminator
                        .as_ref()
                        .unwrap()
                        .kind,
                    TerminatorKind::Abort
                ));
                assert!(reaches(when_false.target, rhs_call.block));
                when_false
            }
            _ => panic!("present-arm cleanup and factory must precede its next conditional"),
        };
    }
    assert!(
        f.instructions.iter().any(
            |i| matches!(i.operation, Operation::NullableWrap { owner, .. } if owner == *fresh)
        )
    );
    crate::ssa::verify::verify_program(&program).unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_success(
        &run_counted_allocations_in_order(&llvm, &[0, 1]),
        if nested_call.is_some() {
            b"pick\noperand\nrhs\nfresh\nskip\n"
        } else if producer_call.is_some() {
            b"operand\nrhs\nfresh\nskip\n"
        } else {
            b"rhs\nfresh\nskip\n"
        },
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PhysicalValueSource {
    Instruction(crate::ssa::model::InstructionId),
    Entry(crate::ssa::model::EntityId),
}

fn unique_incoming_value_definition(
    function: &crate::ssa::model::Function,
    value: crate::ssa::model::EntityId,
) -> &crate::ssa::model::Instruction {
    let PhysicalValueSource::Instruction(definition) =
        unique_incoming_value_source(function, value)
    else {
        panic!("expected an instruction defining {value:?}");
    };
    function.instruction(definition).unwrap()
}

/// Trace the real SSA value through Copy/edge arguments to one physical origin.
fn unique_incoming_value_source(
    function: &crate::ssa::model::Function,
    value: crate::ssa::model::EntityId,
) -> PhysicalValueSource {
    use crate::ssa::model::{Edge, EntityId, Operation, TerminatorKind};
    let edges = |term: &TerminatorKind| -> Vec<Edge> {
        match term {
            TerminatorKind::Branch(edge) => vec![edge.clone()],
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => {
                vec![when_true.clone(), when_false.clone()]
            }
            TerminatorKind::NullableBranch {
                when_null,
                when_non_null,
                ..
            }
            | TerminatorKind::NullableLoanBranch {
                when_null,
                when_non_null,
                ..
            } => {
                vec![when_null.clone(), when_non_null.clone()]
            }
            _ => vec![],
        }
    };
    let mut reachable = std::collections::BTreeSet::new();
    let mut pending = vec![function.entry_block().unwrap()];
    let mut incoming = Vec::new();
    while let Some(id) = pending.pop() {
        if reachable.insert(id) {
            let block = function.block(id).unwrap();
            for edge in edges(&block.terminator.as_ref().unwrap().kind) {
                pending.push(edge.target);
                incoming.push(edge);
            }
        }
    }
    let mut pending = vec![value];
    let mut visited = std::collections::BTreeSet::new();
    let mut definitions = std::collections::BTreeSet::new();
    while let Some(value) = pending.pop() {
        if !visited.insert(value) {
            continue;
        }
        assert!(matches!(value, EntityId::Value(_)));
        if let Some(instruction) = function
            .instructions
            .iter()
            .find(|row| row.results.contains(&value))
        {
            assert!(reachable.contains(&instruction.block));
            if let Operation::Copy { source } = instruction.operation {
                pending.push(EntityId::Value(source));
            } else {
                definitions.insert(PhysicalValueSource::Instruction(instruction.id));
            }
        } else {
            let (block, slot) = function
                .blocks
                .iter()
                .find_map(|block| {
                    block
                        .parameters
                        .iter()
                        .position(|&parameter| parameter == value)
                        .map(|slot| (block.id, slot))
                })
                .unwrap_or_else(|| panic!("missing physical definition for {value:?}"));
            if function.entry_block() == Some(block) {
                definitions.insert(PhysicalValueSource::Entry(value));
                continue;
            }
            let mut found = false;
            for edge in incoming.iter().filter(|edge| edge.target == block) {
                found = true;
                pending.push(edge.arguments[slot]);
            }
            assert!(found, "unbound physical value {value:?}");
        }
    }
    assert_eq!(
        definitions.len(),
        1,
        "{value:?} resolved to {definitions:?}"
    );
    *definitions.first().unwrap()
}
