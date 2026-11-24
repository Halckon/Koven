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

    let twice = plain.replace("inspect(node) }", "inspect(node); inspect(node) }");
    let (result, routed) = route(&twice);
    assert!(!routed, "two uses retain the ordinary Compatibility route");
    crate::ssa::verify::verify_program(&result.unwrap()).unwrap();
}
