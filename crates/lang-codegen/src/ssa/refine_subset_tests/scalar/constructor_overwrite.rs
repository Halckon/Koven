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
    let source = r#"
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

    let effectful = source
        .replace(
            "fun observe",
            "fun make(): Node { println(\"rhs\"); return Node() }\nfun observe",
        )
        .replace("x = Node()", "x = make()");
    let (retained, routes) = super::super::routing::routes_from_entry(&effectful, "main");
    let retained = retained.expect("ordinary nonconstructor call remains legal");
    let caller = retained.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    assert!(!routes.contains(&caller.name), "{routes:?}");
    crate::ssa::verify::verify_program(&retained).unwrap();
    let output =
        crate::native_tests::emit_link_and_run("effectful-overwrite.ko", &effectful, "main");
    assert_success(&output, b"rhs\nfresh\nskip\n");
}
