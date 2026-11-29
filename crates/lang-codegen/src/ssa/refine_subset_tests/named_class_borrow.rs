use super::route;

#[test]
fn ordinary_named_class_borrow_call_refines_without_named_string_receipt() {
    use crate::ssa::model::{EntityId, LoanKind, Operation};

    let definitions = r#"class Node {}
fun inspect(node: Node): Unit { println("seen") }"#;
    let plain = format!("{definitions}\nfun f(own node: Node): Unit {{ inspect(node) }}");
    let anchored = format!(
        "{definitions}\nfun f(own node: Node): Unit {{ val anchor: Int? = null; inspect(node) }}"
    );
    for source in [&anchored, &plain] {
        let ((lowered, routed), receipts) =
            crate::ssa::refine::named_receipt::observe(|| route(source));
        let program = lowered.expect("ordinary Unit lowers both source forms");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "named class Borrow should refine without an unrelated anchor: {source}"
        );
        assert!(
            receipts.is_empty(),
            "String-only named receipt remains unchanged"
        );
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        let callee = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".inspect.d"))
            .unwrap();
        let [EntityId::Value(owner)] = function
            .block(function.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("one original owner")
        };
        let root = function
            .instructions
            .iter()
            .find(|i| i.operation == (Operation::RootPlace { owner: *owner }))
            .unwrap();
        let [EntityId::Place(place)] = root.results.as_slice() else {
            panic!("exact owner root")
        };
        let begin = function
            .instructions
            .iter()
            .position(|i| {
                i.operation
                    == (Operation::BorrowBegin {
                        place: *place,
                        kind: LoanKind::Shared,
                    })
            })
            .unwrap();
        let [EntityId::Loan(loan)] = function.instructions[begin].results.as_slice() else {
            panic!("one real call loan")
        };
        let call = function.instructions.iter().position(|i| matches!(&i.operation, Operation::DirectCall { callee: target, receiver: None, arguments } if *target == callee.id && arguments.as_slice() == [EntityId::Loan(*loan)])).unwrap();
        let end = function
            .instructions
            .iter()
            .position(|i| i.operation == (Operation::BorrowEnd { loan: *loan }))
            .unwrap();
        let releases: Vec<_> = function
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, i)| matches!(i.operation, Operation::Drop { .. }))
            .collect();
        let [(drop, release)] = releases.as_slice() else {
            panic!("one release")
        };
        assert_eq!(release.operation, Operation::Drop { owner: *owner });
        assert!(begin < call && call < end && end < *drop);
    }
    let source = format!("{plain}\nfun main(): Unit {{ f(Node()) }}");
    let output = crate::native_tests::emit_link_and_run("named-class-borrow.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"seen\n");
}

#[test]
fn ordinary_named_class_two_calls_end_each_loan_before_one_owner_drop() {
    use crate::ssa::model::{EntityId, LoanKind, Operation};

    // Former unforced Compatibility control, now with a normal native driver.
    let source = r#"class Node {}
fun inspect(node: Node): Unit { println("seen") }
fun f(own node: Node): Unit { inspect(node); inspect(node) }"#;
    let ((lowered, routed), receipts) =
        crate::ssa::refine::named_receipt::observe(|| route(source));
    assert!(routed, "ordinary double Shared argument call should refine");
    assert!(receipts.is_empty(), "do not use the String receipt");
    let program = lowered.expect("ordinary Unit lowers");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = &program.modules[0];
    let f = module
        .functions
        .iter()
        .find(|f| f.name.contains(".f.d"))
        .unwrap();
    let inspect = module
        .functions
        .iter()
        .find(|f| f.name.contains(".inspect.d"))
        .unwrap();
    let [EntityId::Value(owner)] = f.blocks[0].parameters.as_slice() else {
        panic!("one physical owner parameter");
    };
    let roots = f
        .instructions
        .iter()
        .filter_map(|i| match (&i.operation, i.results.as_slice()) {
            (Operation::RootPlace { owner: root }, [EntityId::Place(place)]) if root == owner => {
                Some(*place)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let mut loans = Vec::new();
    let mut last_end = None;
    for (begin, instruction) in f.instructions.iter().enumerate() {
        let (
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            [EntityId::Loan(loan)],
        ) = (&instruction.operation, instruction.results.as_slice())
        else {
            continue;
        };
        assert!(roots.contains(place), "borrow original owner");
        assert!(
            last_end.is_none_or(|end| end < begin),
            "loans do not cross calls"
        );
        assert!(!loans.contains(loan), "fresh loan each call");
        loans.push(*loan);
        let calls = f
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                matches!(&i.operation,
                    Operation::DirectCall { callee, receiver: None, arguments }
                        if *callee == inspect.id && arguments.as_slice() == [EntityId::Loan(*loan)]
                )
            })
            .map(|(at, _)| at)
            .collect::<Vec<_>>();
        let ends = f
            .instructions
            .iter()
            .enumerate()
            .filter(|(_, i)| i.operation == Operation::BorrowEnd { loan: *loan })
            .map(|(at, _)| at)
            .collect::<Vec<_>>();
        let ([call], [end]) = (calls.as_slice(), ends.as_slice()) else {
            panic!("one direct use and end for each loan");
        };
        assert!(begin < *call && call < end);
        last_end = Some(*end);
    }
    assert_eq!(loans.len(), 2);
    let drops = f
        .instructions
        .iter()
        .enumerate()
        .filter(|(_, i)| matches!(i.operation, Operation::Drop { .. }))
        .collect::<Vec<_>>();
    let [(point, drop)] = drops.as_slice() else {
        panic!("one owner retirement")
    };
    assert_eq!(drop.operation, Operation::Drop { owner: *owner });
    assert!(last_end.unwrap() < *point);
    let triple = source.replace(
        "inspect(node); inspect(node) }",
        "inspect(node); inspect(node); inspect(node) }",
    );
    assert_ne!(triple, source);
    let (result, routed) = route(&triple);
    assert!(!routed, "three uses retain ordinary Compatibility");
    crate::ssa::verify::verify_program(&result.expect("legal Compatibility control")).unwrap();

    let source = format!("{source}\nfun main(): Unit {{ f(Node()) }}");
    let output =
        crate::native_tests::emit_link_and_run("named-class-two-borrows.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"seen\nseen\n");
}
