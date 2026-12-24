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

/// SPEC-1360: a binding the parent already borrows is reborrowed from the parent's own
/// environment; the same-typed callback parameter must not stand in for it.
#[test]
fn nested_callback_reborrows_an_enclosing_binding_from_the_parent_environment() {
    let other = SOURCE
        .replace(
            "fun run(xs: List<Int>)",
            "fun run(xs: List<Int>, other: Int)",
        )
        .replace("y <= x", "y <= other");
    let unit = UnitSource::analyze("nested-other.ko", &other).unwrap();
    unit.assert_frontend_clean();
    let (program, entry) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .expect("the parent lends its shared capture to the child");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let formation = |function: &crate::ssa::model::Function| {
        let mut constructors =
            function
                .instructions
                .iter()
                .filter_map(|inst| match &inst.operation {
                    Operation::ClosureConstruct {
                        thunk, captures, ..
                    } => Some((*thunk, captures.clone())),
                    _ => None,
                });
        let found = constructors.next().unwrap();
        assert!(constructors.next().is_none());
        found
    };
    let (parent_id, _) = formation(module.function(entry).unwrap());
    let parent = module.function(parent_id).unwrap();
    let [EntityId::Loan(_), EntityId::Loan(x)] = parent.blocks[0].parameters.as_slice() else {
        panic!("outer environment plus borrowed x");
    };
    let (_, captures) = formation(parent);
    let [ClosureCaptureOperand::Shared(captured)] = captures.as_slice() else {
        panic!("one shared capture");
    };
    let source = parent
        .instructions
        .iter()
        .find_map(|inst| match inst.operation {
            Operation::SharedReborrow { source } if inst.results == [EntityId::Loan(*captured)] => {
                Some(source)
            }
            _ => None,
        })
        .expect("the child stores a reborrow");
    assert_ne!(source, *x);
}
