use super::routing::routes_from_entry;
use crate::ssa::model::{EntityId, Operation};

#[test]
fn ordinary_borrowed_class_field_argument_closes_only_the_child() {
    let (result, routes) = routes_from_entry(
        r#"class C(val s: String) {
    fun viaThis(): Int = count(this.s)
}
fun count(s: String): Int = 3
fun viaParam(c: C): Int = count(c.s)
fun entry(c: C): Int { viaParam(c); return c.viaThis() }
"#,
        "entry",
    );
    let program = result.expect("ordinary Unit lowers both imported field loans");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = &program.modules[0];
    let count = module
        .functions
        .iter()
        .find(|f| f.name.contains(".count.d"))
        .unwrap()
        .id;

    for name in [".viaParam.d", ".C.viaThis.s"] {
        let function = module
            .functions
            .iter()
            .find(|f| f.name.contains(name))
            .unwrap_or_else(|| panic!("missing reachable {name}"));
        assert!(routes.contains(&function.name), "{name}: {routes:?}");
        let [EntityId::Loan(parent)] = function
            .block(function.entry_block().unwrap())
            .unwrap()
            .parameters
            .as_slice()
        else {
            panic!("{name}: expected the imported shared loan");
        };
        let relevant: Vec<_> = function
            .instructions
            .iter()
            .filter(|instruction| !matches!(instruction.operation, Operation::Constant(_)))
            .collect();
        let [projection, call, end] = relevant.as_slice() else {
            panic!("{name}: unexpected child-loan operations: {relevant:?}");
        };
        let (Operation::SharedHeapFieldLoan { base, field: 0 }, [EntityId::Loan(child)]) =
            (&projection.operation, projection.results.as_slice())
        else {
            panic!("{name}: expected a shared field reborrow");
        };
        assert_eq!(base, parent);
        assert_ne!(child, parent);
        assert!(matches!(
            &call.operation,
            Operation::DirectCall { callee, receiver: None, arguments }
                if *callee == count && arguments == &[EntityId::Loan(*child)]
        ));
        assert!(matches!(
            end.operation,
            Operation::BorrowEnd { loan } if loan == *child
        ));
    }
}
