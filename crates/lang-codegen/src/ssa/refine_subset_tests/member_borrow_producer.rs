//! Declaration admission is independent of caller result transport.
use super::routing::routes_from_entry;

#[test]
fn member_borrow_producer_preflight_preserves_uncalled_concrete_and_generic_members() {
    let source = r#"
class Left(val item: String) {
    borrow fun get(): borrow String from this = this.item
}
class Right<T>(val item: T) {
    borrow fun get(): borrow T from this = (this.item)
}
fun f(): Unit {}
"#;
    let (result, _) = routes_from_entry(source, "f");
    let program = result.expect("receiver declaration admitted without a fabricated call");
    crate::ssa::verify::verify_program(&program).unwrap();
    assert_eq!(program.modules[0].functions.len(), 1);
}

#[test]
fn member_borrow_producer_caller_uses_receiver_loan_until_binding_end() {
    for suffix in ["", "<T>"] {
        let field = if suffix.is_empty() { "String" } else { "T" };
        let owner = if suffix.is_empty() {
            "Holder"
        } else {
            "Holder<String>"
        };
        let source = format!(
            r#"
class Holder{suffix}(val item: {field}) {{
    borrow fun get(): borrow {field} from this = this.item
}}
fun consume(own x: {owner}): Unit {{}}
fun run(): Unit {{
    val holder = Holder("kept")
    block {{ borrow val leaf = holder.get(); println(leaf) }}
    consume(holder)
}}
"#
        );
        let (result, routes) = routes_from_entry(&source, "run");
        let program = result.expect("proved member caller and producer");
        crate::ssa::verify::verify_program(&program).unwrap();
        assert!(!routes.is_empty());
    }
}
