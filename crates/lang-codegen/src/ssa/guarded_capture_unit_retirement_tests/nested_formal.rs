//! The child's shared capture comes from the current invocation, not outer storage.
use super::*;

const SOURCE: &str = r#"
fun visit(xs: List<Int>, action: (Int) -> Unit) { for (element in xs) { action(element) } }
fun countMatching(xs: List<Int>, predicate: (Int) -> Boolean): Int {
    var n = 0
    for (element in xs) { if (predicate(element)) { n += 1 } }
    return n
}
fun run(xs: List<Int>) {
    visit(xs, { x -> println("${countMatching(xs, { y -> y <= x })}") })
}
"#;

#[test]
fn nested_callback_formal_is_reborrowed_from_this_invocation() {
    let unit = UnitSource::analyze("nested-formal.ko", SOURCE).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("synchronous child borrows the callback parameter");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let formation = |function: &crate::ssa::model::Function| {
        let mut constructors = function.instructions.iter().filter_map(|inst| {
            let Operation::ClosureConstruct {
                thunk, captures, ..
            } = &inst.operation
            else {
                return None;
            };
            let [ClosureCaptureOperand::Shared(loan)] = captures.as_slice() else {
                panic!("one shared capture");
            };
            let [EntityId::Value(owner)] = inst.results.as_slice() else {
                panic!("one concrete closure");
            };
            Some((*thunk, *loan, *owner))
        });
        let found = constructors.next().unwrap();
        assert!(constructors.next().is_none());
        found
    };
    let (parent_id, _, _) = formation(module.function(entry).unwrap());
    let parent = module.function(parent_id).unwrap();
    let [EntityId::Loan(env), EntityId::Loan(x)] = parent.blocks[0].parameters.as_slice() else {
        panic!("outer environment plus borrowed x");
    };
    assert_ne!(env, x);
    let (child_id, captured, owner) = formation(parent);
    assert_ne!(parent_id, child_id);
    assert!(parent.instructions.iter().any(|inst| {
        inst.results == [EntityId::Loan(captured)]
            && inst.operation == Operation::SharedReborrow { source: *x }
    }));
    assert_eq!(
        parent
            .instructions
            .iter()
            .filter(|inst| inst.operation == Operation::Drop { owner })
            .count(),
        1
    );
    assert!(
        !parent
            .instructions
            .iter()
            .any(|inst| inst.operation == Operation::BorrowEnd { loan: *x })
    );
}

#[test]
fn nested_callback_formal_does_not_admit_same_typed_enclosing_binding() {
    let other = SOURCE
        .replace(
            "fun run(xs: List<Int>)",
            "fun run(xs: List<Int>, other: Int)",
        )
        .replace("y <= x", "y <= other");
    let unit = UnitSource::analyze("nested-other.ko", &other).unwrap();
    unit.assert_frontend_clean();
    let error = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .err()
        .expect("a different outer source must not use the parameter route");
    assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
}
