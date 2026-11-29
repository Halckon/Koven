//! Existing ordinary admission boundary: a second synchronous List result before Range.
use super::*;
use crate::{
    ownership_checking::{BorrowBindingStorage, UnitLoanTarget, UnitValueDeliveryKind},
    type_checking::{
        BorrowReturnOrigin, IntrinsicTypeConstructor, UnitCallTarget, UnitExpressionId,
        UnitTypeKind,
    },
};

pub(in crate::ownership_checking::compilation_unit) fn composed_fixture(
    rooted: bool,
    carrier: &str,
    tail: &str,
) -> (Fixture, usize) {
    const STD_RANGE: &str = include_str!("../../../../../lang-std/koven/algorithms/ranges.ko");
    const APP: &str = r#"
fun first(input: List<Int>): borrow List<Int> from input = input
fun second(input: List<Int>): borrow List<Int> from input = input
fun observe(part: View<Int>): Unit {}
fun consume(own items: List<Int>): Unit {}
fun run(): Unit {
    val xs = listOf(7, 9)
    borrow val part = CARRIER
    TAIL
}
"#;
    let app = APP.replace("CARRIER", &carrier).replace("TAIL", tail);
    if rooted {
        (
            Fixture::with_range_setup(
                &[
                    ("koven/algorithms/ranges.ko", STD_RANGE),
                    (
                        "app/main.ko",
                        &format!("package app\nimport koven.algorithms.take\n{app}"),
                    ),
                ],
                &[0],
                &[0],
                Some("root"),
                standard_environments(),
            ),
            1,
        )
    } else {
        let std_range = STD_RANGE
            .strip_prefix("package koven.algorithms\n")
            .unwrap();
        (
            Fixture::with_range_setup(
                &[("trusted.ko", &format!("{std_range}\n{app}"))],
                &[0],
                &[0],
                None,
                standard_environments(),
            ),
            0,
        )
    }
}

#[test]
fn trusted_range_two_list_results_publish_only_the_real_lexical_handoff() {
    for rooted in [false, true] {
        for (two_hop, early) in [(false, false), (true, false), (false, true), (true, true)] {
            let provider = if two_hop {
                "second(first(xs))"
            } else {
                "first(xs)"
            };
            let carrier = format!("take({provider}, 1)");
            let tail = if early {
                "consume(xs); observe(part)"
            } else {
                "observe(part); consume(xs)"
            };
            let (fixture, app_index) = composed_fixture(rooted, &carrier, tail);
            let unit = fixture.source(app_index);
            let id = |text| UnitExpressionId::new(unit, fixture.expression(app_index, text));
            let first = id("first(xs)");
            let outer = id(provider);
            let range = id(&carrier);
            let type_call = |id| {
                fixture
                    .typed
                    .types()
                    .call(id)
                    .expect("actual qualified typed call")
            };
            let producer = type_call(range);
            let UnitCallTarget::Declaration(take) = producer.target() else {
                panic!("trusted actual std Range declaration");
            };
            let declaration = &fixture.names.names().index().declarations()[take.index()];
            assert_eq!(declaration.name(), "take");
            assert_eq!(declaration.source_unit(), fixture.source(0));
            assert!(matches!(
                producer.result_source(),
                crate::type_checking::CallableResultSource::Carrier(_)
            ));
            for (call, name) in [
                (first, "first"),
                (outer, if two_hop { "second" } else { "first" }),
            ] {
                let call = type_call(call);
                let UnitCallTarget::Declaration(target) = call.target() else {
                    panic!("actual direct Borrow return");
                };
                let declaration = &fixture.names.names().index().declarations()[target.index()];
                assert_eq!(declaration.name(), name);
                assert_eq!(declaration.source_unit(), unit);
                assert_ne!(target, take);
                assert_eq!(
                    call.borrow_return().unwrap().origin(),
                    BorrowReturnOrigin::Parameter(0)
                );
                assert!(matches!(
                    fixture.typed.types().types().get(call.return_type()),
                    Some(UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::List,
                        ..
                    })
                ));
            }
            let raw = fixture.shared();
            if early {
                let code = "L0135";
                let found = raw
                    .diagnostics()
                    .iter()
                    .find(|d| d.code().to_string() == code)
                    .unwrap_or_else(|| {
                        panic!(
                            "first ordinary boundary for {rooted}/{two_hop}/{early}: {:?}",
                            raw.diagnostics()
                        )
                    });
                assert_eq!(
                    found.primary_span().source_id(),
                    fixture.parsed[app_index].source_id()
                );
                let actual = fixture.sources.slice(found.primary_span()).unwrap();
                assert_eq!(actual, "xs");
                eprintln!(
                    "nested List→Range FE {rooted}/{two_hop}/{early}: {code} at {actual:?}: {}",
                    found.message()
                );
                assert!(raw.borrow_results().bindings().is_empty());
                assert!(raw.validate().is_err());
                continue;
            }
            let checked = raw
                .validate()
                .unwrap_or_else(|r| panic!("one-hop control: {:?}", r.diagnostics()));
            let owned = checked.ownership();
            let [binding] = owned.borrow_results().bindings() else {
                panic!("one actual typed Range binding");
            };
            assert_eq!(binding.storage(), BorrowBindingStorage::NewRangeDescriptor);
            assert_eq!(binding.initializer(), range);
            let owner = fixture.local(app_index, "xs");
            assert!(
                matches!(binding.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == owner)
            );
            assert_eq!(binding.upstream_range_source().unwrap().call(), outer);
            let specialized = checked.nested_range_binding(binding.binding());
            if two_hop {
                let packet = specialized.expect("ordinary fully validated nested Range packet");
                assert_eq!(packet.root(), owner);
                assert_eq!(
                    packet.source_chain().map(|link| link.call()),
                    [range, outer, first],
                );
                assert_eq!(
                    packet.source_chain().map(|link| link.argument())[..2],
                    [outer, first],
                );
                assert!(owned.borrow_results().ends().iter().any(|row| {
                    row.binding() == binding.binding() && row.point() == packet.end()
                }));
                assert!(
                    owned
                        .borrow_results()
                        .call_uses()
                        .iter()
                        .all(|fact| { fact.call() != outer || fact.argument() != first })
                );
            } else {
                assert!(specialized.is_none());
            }
            assert!(
                owned
                    .borrow_results()
                    .ends()
                    .iter()
                    .any(|row| row.binding() == binding.binding())
            );
            let consume = id("consume(xs)");
            assert_eq!(
                owned
                    .value_deliveries()
                    .iter()
                    .filter(|row| row.call() == consume
                        && row.kind() == UnitValueDeliveryKind::Move
                        && row
                            .place()
                            .is_some_and(|place| place.is_root() && place.root() == owner))
                    .count(),
                1
            );
        }
    }
}

#[test]
fn grouped_two_hop_range_reports_the_actual_early_owner_move_without_publishing_facts() {
    for rooted in [false, true] {
        let (fixture, app_index) = composed_fixture(
            rooted,
            "(take(second(first(xs)), 1))",
            "consume(xs); observe(part)",
        );
        let file = &fixture.parsed[app_index];
        let ast = file.ast();
        let consume = fixture.expression(app_index, "consume(xs)");
        let node = ast.expressions().get(consume).unwrap();
        let crate::parser::Expression::Call { arguments, .. } = node.payload() else {
            panic!("actual terminal owner move");
        };
        let [operand] = arguments.as_slice() else {
            panic!("sole consuming argument");
        };
        let offending = ast.expressions().get(operand.value).unwrap().span();
        assert_eq!(offending.source_id(), file.source_id());
        assert_eq!(fixture.sources.slice(offending), Ok("xs"));

        let owned = fixture.shared();
        let [diagnostic] = owned.diagnostics() else {
            panic!(
                "expected only the attempted move conflict: {:?}",
                owned.diagnostics()
            );
        };
        assert_eq!(diagnostic.code().to_string(), "L0135");
        assert_eq!(diagnostic.primary_span(), offending);
        assert!(owned.deferred().is_empty());
        assert!(owned.borrow_results().bindings().is_empty());
        assert!(owned.borrow_results().ends().is_empty());
        assert!(owned.value_deliveries().is_empty());
        assert!(owned.validate().is_err());
    }
}
