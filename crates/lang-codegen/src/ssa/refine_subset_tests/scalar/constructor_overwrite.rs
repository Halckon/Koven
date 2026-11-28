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
        assert_effectful_overwrite(&effectful, rooted, None);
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
    let computed = source.replace("x = make(7)", "x = make(3 + 4)");
    assert_ne!(computed, source);
    for rooted in [false, true] {
        assert_effectful_overwrite(&source, rooted, Some(7));
        assert_computed_factory_stays_compatible(&computed, rooted);
    }
}

fn assert_computed_factory_stays_compatible(source: &str, rooted: bool) {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource, ssa::verify::verify_program,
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
    let (program, entry) = lowered.expect("computed factory remains supported by Compatibility");
    let f = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    assert!(!routes.contains(&f.name), "{routes:?}");
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
}

fn assert_effectful_overwrite(source: &str, rooted: bool, literal: Option<i128>) {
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
    let rhs_text = literal.map_or_else(|| "make()".to_owned(), |n| format!("make({n})"));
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
    if literal.is_some() {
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
    if let Some(expected) = literal {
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
        assert!(f.instructions.iter().any(|instruction| {
            instruction.results.as_slice() == [*argument]
                && instruction.operation == Operation::Constant(ScalarConstant::Integer(expected))
        }));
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
        let TerminatorKind::Branch(next) = &block.terminator.as_ref().unwrap().kind else {
            panic!("present-arm cleanup and factory must precede its next conditional")
        };
        edge = next;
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
        b"rhs\nfresh\nskip\n",
    );
}
