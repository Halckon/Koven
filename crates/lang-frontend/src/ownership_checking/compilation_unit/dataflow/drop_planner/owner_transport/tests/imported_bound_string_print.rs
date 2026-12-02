use super::*;
use crate::ownership_checking::{
    UnitDropPoint, UnitDropTarget, UnitLoanTarget, UnitReceiverOwnershipKind,
};

#[test]
fn imported_interface_bound_receiver_allows_exact_normal_temporary_print_end() {
    const P11: &str = r#"
interface Named { fun name(): String }
class Dog() : Named { override fun name(): String = "dog" }
fun <T : Named> greet(x: T): Unit { println(x.name()) }
fun main(): Unit { greet(Dog()) }
"#;
    let concrete = P11.replace("fun <T : Named> greet(x: T)", "fun greet(x: Dog)");
    let non_print = P11.replace("println(x.name())", "observe(x.name())")
        + "\nfun observe(s: String): Unit { println(s) }";
    for (source, consumer, expected) in [
        (P11, "println(x.name())", true),
        (concrete.as_str(), "println(x.name())", false),
        (non_print.as_str(), "observe(x.name())", false),
    ] {
        let fixture = Fixture::standard_source("p11-candidate.ko", source, true);
        let parts = fixture.prepublication_parts();
        with_fixture_checker(&fixture, &parts, false, |checker| {
            let analyzed = checker
                .run()
                .expect("real imported reborrow and ordinary drop facts");
            let qualify =
                |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
            let receiver_call = qualify("x.name()");
            let call = qualify(consumer);
            let x = fixture.symbol(0, "x");
            let [retired] = analyzed
                .receiver_call_return_ends
                .iter()
                .filter(|row| row.receiver().call() == receiver_call)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual imported receiver End: {source}");
            };
            assert_eq!(
                retired.receiver().kind(),
                UnitReceiverOwnershipKind::SharedLoan
            );
            assert!(
                !analyzed
                    .drops
                    .iter()
                    .any(|row| row.target() == UnitDropTarget::Named(x))
            );
            let ends = analyzed
                .direct_call_loan_ends
                .iter()
                .filter(|row| row.loan().call() == call)
                .collect::<Vec<_>>();
            if !expected {
                assert!(
                    ends.is_empty(),
                    "this candidate does not authorize the outer End: {source}"
                );
                return;
            }
            let [end] = ends.as_slice() else {
                panic!("one actual trusted outer End");
            };
            let point = UnitDropPoint::CallReturn(call);
            assert_eq!(end.point(), point);
            assert_eq!(end.loan().argument(), receiver_call);
            assert_eq!(
                end.loan().target(),
                &UnitLoanTarget::Temporary(receiver_call)
            );
            assert_eq!(end.preceding_call_loan_ends(), 0);
            assert_eq!(end.preceding_drops(), 0);
            let [drop] = analyzed
                .drops
                .iter()
                .filter(|row| row.point() == point)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one ordinary result temporary Drop");
            };
            assert_eq!(drop.target(), UnitDropTarget::Temporary(receiver_call));
            assert_eq!(fixture.sources.slice(drop.value_origin()), Ok("x.name()"));
        });
    }
}
