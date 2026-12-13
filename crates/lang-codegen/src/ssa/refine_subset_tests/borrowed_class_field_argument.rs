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

#[test]
fn ordinary_resource_value_receiver_field_closes_only_the_child() {
    let (result, routes) = routes_from_entry(
        r#"class Guard(val id: Int) {
    deinit() { println("drop") }
}
value class Lease(val guard: Guard) {
    fun inspect(): Int = observe(this.guard)
}
fun observe(guard: Guard): Int = 3
fun entry(lease: Lease): Int = lease.inspect()
"#,
        "entry",
    );
    let program = result.expect("ordinary Unit lowers the inline borrowed receiver");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = &program.modules[0];
    let observe = module
        .functions
        .iter()
        .find(|f| f.name.contains(".observe.d"))
        .unwrap()
        .id;
    let method = module
        .functions
        .iter()
        .find(|f| f.name.contains(".Lease.inspect.s"))
        .expect("reachable borrowed method");
    assert!(routes.contains(&method.name), "{routes:?}");
    let [EntityId::Loan(parent)] = method
        .block(method.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("the receiver must be the imported loan");
    };
    let relevant: Vec<_> = method
        .instructions
        .iter()
        .filter(|instruction| !matches!(instruction.operation, Operation::Constant(_)))
        .collect();
    let [projection, call, end] = relevant.as_slice() else {
        panic!("unexpected reborrow shape: {relevant:?}");
    };
    let (Operation::SharedFieldLoan { base, field: 0 }, [EntityId::Loan(child)]) =
        (&projection.operation, projection.results.as_slice())
    else {
        panic!("expected a child loan of the inline field");
    };
    assert_eq!(base, parent);
    assert_ne!(child, parent);
    assert!(matches!(
        &call.operation,
        Operation::DirectCall { callee, receiver: None, arguments }
            if *callee == observe && arguments == &[EntityId::Loan(*child)]
    ));
    assert!(matches!(end.operation, Operation::BorrowEnd { loan } if loan == *child));
}
