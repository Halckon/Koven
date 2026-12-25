//! Read through one ordered heap field following one checked List index.
use crate::{
    native_tests::boxed_enum_tests::{
        assert_success, run_counted_allocations, unit_source::UnitSource,
    },
    ssa::{
        model::{EntityId, LoanKind, Operation, Origin, PlaceAccess, TerminatorKind},
        refine::observe_routing,
    },
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
};

/// The narrow indexed receipt is absent, yet every allocation is still released once.
fn assert_ordinary_read(name: &str, source: &str, allocations: usize, expected: &[u8]) {
    let unit = UnitSource::analyze(name, source).unwrap();
    unit.assert_frontend_clean();
    assert!(!unit.ownership().drops().iter().any(|drop| {
        matches!(drop.point(), UnitDropPoint::AfterExpression(member)
            if unit.ownership().indexed_copy_field_owner(member).is_some())
    }));
    let main = unit.declaration("main", SymbolKind::Function);
    let (program, entry) = unit
        .lower_entry(main)
        .expect("ordinary element read lowers");
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_success(&run_counted_allocations(&llvm, allocations), expected);
}

#[test]
fn nested_indexed_copy_field_closes_child_then_element_before_owner() {
    let source = r#"
class Leaf(val n: Int)
class Holder(val nested: Leaf)
fun indexed(own xs: List<Holder>, i: Int): Int {
    return xs[i].nested.n
}
fun main(): Unit {
    if (indexed(listOf(Holder(Leaf(17)), Holder(Leaf(41))), 1) == 41) {
        println("selected")
    }
}
"#;
    let unit = UnitSource::analyze("nested-indexed-copy.ko", source).unwrap();
    let [(member, root)] = unit
        .ownership()
        .drops()
        .iter()
        .filter_map(|drop| {
            let (UnitDropPoint::AfterExpression(member), UnitDropTarget::Named(root)) =
                (drop.point(), drop.target())
            else {
                return None;
            };
            (unit.ownership().indexed_copy_field_owner(member) == Some(root))
                .then_some((member, root))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one final member owns the cleanup");
    };
    assert_eq!(
        unit.ownership()
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(root))
            .count(),
        1
    );
    let ast = unit.parsed().ast().expressions();
    assert_eq!(
        unit.sources()
            .slice(ast.get(member.expression()).unwrap().span()),
        Ok("xs[i].nested.n")
    );
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.expect("ordinary compiled nested field");
    let f = program
        .module(entry.module())
        .unwrap()
        .functions
        .iter()
        .find(|func| func.name.contains(".indexed.d"))
        .unwrap();
    assert!(routes.contains(&f.name), "{routes:?}");
    let [block] = f.blocks.as_slice() else {
        panic!("one source normal block");
    };
    let [EntityId::Value(owner), EntityId::Loan(index)] = block.parameters.as_slice() else {
        panic!("owned List and shared Int parameters");
    };
    let [
        read_index,
        place,
        element,
        child,
        leaf,
        end_child,
        end_element,
        drop,
    ] = f.instructions.as_slice()
    else {
        panic!("one ordered chain: {:?}", f.instructions);
    };
    assert_eq!(
        read_index.operation,
        Operation::Read {
            source: PlaceAccess::Loan(*index)
        }
    );
    let [EntityId::Value(i)] = read_index.results.as_slice() else {
        panic!("Int result");
    };
    assert_eq!(
        place.operation,
        Operation::ContainerElementPlace {
            owner: EntityId::Value(*owner),
            index: *i
        }
    );
    let [EntityId::Place(checked)] = place.results.as_slice() else {
        panic!("one checked place");
    };
    assert_eq!(
        element.operation,
        Operation::BorrowBegin {
            place: *checked,
            kind: LoanKind::Shared
        }
    );
    let [EntityId::Loan(parent)] = element.results.as_slice() else {
        panic!("element loan");
    };
    assert_eq!(
        child.operation,
        Operation::SharedHeapFieldLoan {
            base: *parent,
            field: 0
        }
    );
    let Origin::Source(child_span) = child.origin else {
        panic!("qualified intermediate field");
    };
    assert_eq!(unit.sources().slice(child_span), Ok("xs[i].nested"));
    let [EntityId::Loan(child)] = child.results.as_slice() else {
        panic!("child loan");
    };
    assert_eq!(
        leaf.operation,
        Operation::HeapFieldRead {
            receiver: *child,
            field: 0
        }
    );
    let [EntityId::Value(value)] = leaf.results.as_slice() else {
        panic!("Copy Int result");
    };
    assert_eq!(end_child.operation, Operation::BorrowEnd { loan: *child });
    assert_eq!(
        end_element.operation,
        Operation::BorrowEnd { loan: *parent }
    );
    assert_eq!(drop.operation, Operation::Drop { owner: *owner });
    assert_eq!(
        block.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return {
            values: vec![*value]
        }
    );
    let (function, parent, child) = (f.id, *parent, *child);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_success(
        &run_counted_allocations(&llvm, 5),
        b"selected
",
    );

    let mut invalid = program;
    let bad = invalid
        .module_mut(entry.module())
        .unwrap()
        .function_mut(function)
        .unwrap();
    bad.instructions[5].operation = Operation::BorrowEnd { loan: parent };
    bad.instructions[6].operation = Operation::BorrowEnd { loan: child };
    assert!(
        crate::ssa::verify::verify_program(&invalid).is_err(),
        "releasing the parent element while the child is live must fail"
    );

    let deeper = source
        .replace(
            "class Holder(val nested: Leaf)",
            "class Middle(val child: Leaf)
class Holder(val nested: Middle)",
        )
        .replace("xs[i].nested.n", "xs[i].nested.child.n")
        .replace(
            "Holder(Leaf(17)), Holder(Leaf(41))",
            "Holder(Middle(Leaf(17))), Holder(Middle(Leaf(41)))",
        );
    // Deeper paths have no narrow receipt and use the ordinary element field read (SPEC-1375).
    assert_ordinary_read("deeper-indexed-copy.ko", &deeper, 7, b"selected\n");
}

#[test]
fn indexed_local_copy_is_detached_before_the_return_arithmetic() {
    use crate::ssa::model::CheckedArithmeticOperator;
    let source = r#"
class Leaf(val n: Int)
class Holder(val nested: Leaf)
fun indexed(own xs: List<Holder>, i: Int): Int {
    val copied = xs[i].nested.n
    return copied + 1
}
fun main(): Unit {
    if (indexed(listOf(Holder(Leaf(17)), Holder(Leaf(41))), 1) == 42) {
        println("detached")
    }
}
"#;
    let unit = UnitSource::analyze("indexed-copy-local.ko", source).unwrap();
    unit.assert_frontend_clean();
    let [(member, root)] = unit
        .ownership()
        .drops()
        .iter()
        .filter_map(|drop| {
            let (UnitDropPoint::AfterExpression(member), UnitDropTarget::Named(root)) =
                (drop.point(), drop.target())
            else {
                return None;
            };
            (unit.ownership().indexed_copy_field_owner(member) == Some(root))
                .then_some((member, root))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact initializer drop");
    };
    assert_eq!(
        unit.ownership()
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(root))
            .count(),
        1
    );
    assert_eq!(
        unit.sources().slice(
            unit.parsed()
                .ast()
                .expressions()
                .get(member.expression())
                .unwrap()
                .span()
        ),
        Ok("xs[i].nested.n")
    );
    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.expect("ordinary Unit local Copy use");
    let f = program
        .module(entry.module())
        .unwrap()
        .functions
        .iter()
        .find(|f| f.name.contains(".indexed.d"))
        .unwrap();
    assert!(routes.contains(&f.name), "{routes:?}");
    let head = f.block(f.entry_block().unwrap()).unwrap();
    let [EntityId::Value(owner), EntityId::Loan(_)] = head.parameters.as_slice() else {
        panic!("the whole owned List is alive on call entry");
    };
    let [(place_at, checked)] = f.instructions.iter().enumerate().filter_map(|(position, instruction)| {
        if !matches!(instruction.operation, Operation::ContainerElementPlace { owner: value, .. }
            if value == EntityId::Value(*owner)) { return None; }
        let [EntityId::Place(checked)] = instruction.results.as_slice() else { return None; };
        Some((position,*checked))
    }).collect::<Vec<_>>()[..] else { panic!("once-only checked element address"); };
    let element_at = place_at + 1;
    let [EntityId::Loan(element)] = f.instructions[element_at].results.as_slice() else {
        panic!("element loan");
    };
    assert_eq!(
        f.instructions[element_at].operation,
        Operation::BorrowBegin {
            place: checked,
            kind: LoanKind::Shared
        }
    );
    let [EntityId::Loan(child)] = f.instructions[element_at + 1].results.as_slice() else {
        panic!("child loan");
    };
    assert_eq!(
        f.instructions[element_at + 1].operation,
        Operation::SharedHeapFieldLoan {
            base: *element,
            field: 0
        }
    );
    let read = &f.instructions[element_at + 2];
    assert_eq!(
        read.operation,
        Operation::HeapFieldRead {
            receiver: *child,
            field: 0
        }
    );
    let [EntityId::Value(copied)] = read.results.as_slice() else {
        panic!("Copy result");
    };
    assert_eq!(
        f.instructions[element_at + 3].operation,
        Operation::BorrowEnd { loan: *child }
    );
    assert_eq!(
        f.instructions[element_at + 4].operation,
        Operation::BorrowEnd { loan: *element }
    );
    assert_eq!(
        f.instructions[element_at + 5].operation,
        Operation::Drop { owner: *owner }
    );
    let [add] = f.instructions[element_at+6..].iter().filter(|instruction| matches!(
        instruction.operation, Operation::CheckedArithmetic { operator: CheckedArithmeticOperator::Add, left, .. }
            if left == *copied)).collect::<Vec<_>>()[..] else {
        panic!("the exact detached value reaches the later checked add");
    };
    let Origin::Source(add_span) = add.origin else {
        panic!("qualified add");
    };
    assert_eq!(unit.sources().slice(add_span), Ok("copied + 1"));
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_success(&run_counted_allocations(&llvm, 5), b"detached\n");

    // Without the sealed continuation the same read takes the ordinary route (SPEC-1375).
    let outside = source
        .replace("return copied + 1", "return i + 1")
        .replace("1) == 42", "1) == 2");
    assert_ordinary_read("indexed-copy-unused-local.ko", &outside, 5, b"detached\n");
}
