//! Strict Unit proof and neighboring controls for bounded return handoff.
use super::*;
use crate::ownership_checking::{
    UnitDropTarget, UnitIterationCleanupAction as Action, UnitLoanAction,
    compilation_unit::formed_tests::Fixture,
};
#[test]
fn returning_argument_retires_transported_source_before_owner_in_planner_probe() {
    assert_return_cleanup("if (stop) { return } else 1", None, false);
}

#[test]
fn else_returning_argument_retires_transported_source_before_owner() {
    assert_return_cleanup("if (stop) 1 else { return }", None, false);
}

#[test]
fn owned_parameter_returning_argument_retires_original_entry_owner() {
    assert_return_cleanup("if (stop) { return } else 1", Some(1), false);
}

#[test]
fn owned_parameter_before_condition_retires_original_entry_owner() {
    assert_return_cleanup("if (stop) { return } else 1", Some(0), false);
}

#[test]
fn factory_owned_list_retires_the_real_local_before_return() {
    assert_return_cleanup("if (stop) { return } else 1", None, true);
}

fn assert_return_cleanup(conditional: &str, owner_slot: Option<usize>, factory_owner: bool) {
    let parameter_owner = owner_slot.is_some();
    let source = "fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(xs: List<Int>, n: Int): Unit {
            if (xs.size == 2 && n == 1) { println(\"borrowed\") }
        }
        fun consume(own xs: List<Int>): Unit {
            if (xs.size == 2) { println(\"moved\") }
        }
        fun run(stop: Boolean): Unit {
            val xs = listOf(7, 9)
            observe(id(xs), if (stop) { return } else 1)
            consume(xs)
        }
        fun entry(): Unit { run(true); run(false) }"
        .replace("if (stop) { return } else 1", conditional);
    let source = if parameter_owner {
        source
            .replace(
                "run(stop: Boolean): Unit {\n            val xs = listOf(7, 9)",
                "run(stop: Boolean, own xs: List<Int>): Unit {",
            )
            .replace(
                "run(true); run(false)",
                "run(true, listOf(7, 9)); run(false, listOf(7, 9))",
            )
    } else {
        source
    };
    let source = if owner_slot == Some(0) {
        source
            .replace(
                "stop: Boolean, own xs: List<Int>",
                "own xs: List<Int>, stop: Boolean",
            )
            .replace(
                "run(true, listOf(7, 9)); run(false, listOf(7, 9))",
                "run(listOf(7, 9), true); run(listOf(7, 9), false)",
            )
    } else {
        source
    };
    let source = if factory_owner {
        format!(
            "fun fresh(): List<Int> = listOf(7, 9)\n{}",
            source.replace("val xs = listOf(7, 9)", "val xs = fresh()")
        )
    } else {
        source
    };
    let call = format!("observe(id(xs), {conditional})");
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("list-borrow-early-argument.ko", &source, rooted);
        let expression =
            |syntax| UnitExpressionId::new(fixture.source(0), fixture.expression(0, syntax));
        let outer = expression(&call);
        let control = expression(conditional);
        let inner = expression("id(xs)");
        let exit = DropPoint::ControlTransfer(expression("return"));
        let unit = fixture.source(0);
        let (prefix, kind) = if parameter_owner {
            (
                "own xs:",
                crate::name_resolution::SymbolKind::ValueParameter,
            )
        } else {
            ("val xs =", crate::name_resolution::SymbolKind::Variable)
        };
        let local_offset = source.rfind(prefix).unwrap() + "own ".len();
        let local = fixture.names.names().source_units()[unit.index()]
            .resolution()
            .symbols()
            .iter()
            .find(|symbol| {
                symbol.span().start() == local_offset
                    && symbol.name() == "xs"
                    && symbol.kind() == kind
            })
            .map(|symbol| crate::name_resolution::UnitSymbolId::new(unit, symbol.id()))
            .expect("actual List owner, not an equally named parameter");
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        let [fact] = owned.borrow_results().call_uses() else {
            panic!("one actual checker handoff");
        };
        assert_eq!(
            (fact.call(), fact.argument(), fact.expression()),
            (outer, inner, inner)
        );
        let [normal] = owned.borrow_call_transports() else {
            panic!(
                "one actual normal retirement: {:?}",
                owned.borrow_call_transports()
            );
        };
        let [consumer, transported] = normal.ended_loans();
        assert_eq!((consumer.call(), consumer.argument()), (outer, inner));
        assert_eq!(transported.call(), inner);
        assert_eq!(transported.argument(), fact.source_loan().argument());
        assert_eq!(transported.target(), fact.origin());

        let [retirement] = owned.return_borrow_retirements.as_slice() else {
            panic!("one sealed actual exit, independent of observation");
        };
        assert_eq!(retirement.control, control);
        assert_eq!(DropPoint::ControlTransfer(retirement.exit), exit);
        assert_eq!(
            (&retirement.consumer, &retirement.source),
            (consumer, transported)
        );
        assert_eq!(retirement.owner_drop.point(), exit);
        assert_eq!(retirement.owner_drop.target(), UnitDropTarget::Named(local));
        if parameter_owner {
            assert_eq!(retirement.owner_drop.value_origin().start(), local_offset);
        }

        let [catalog] = owned.loan_action_observations() else {
            panic!("one source observation");
        };
        let actions = catalog.actions();
        let transfers: Vec<_> = actions
            .iter()
            .enumerate()
            .filter_map(|(i, action)| match action {
                UnitLoanAction::BorrowConsumerTransfer {
                    source,
                    consumer,
                    argument,
                } if (source, *consumer, *argument) == (transported, outer, inner) => Some(i),
                _ => None,
            })
            .collect();
        let [transfer] = transfers.as_slice() else {
            panic!("one exact planner transport: {actions:?}");
        };
        let cleanup: Vec<_> = actions
            .iter()
            .enumerate()
            .filter_map(|(i, action)| match action {
                UnitLoanAction::Cleanup { point, action } if *point == exit => Some((i, action)),
                _ => None,
            })
            .collect();
        let child = cleanup
            .iter()
            .find_map(|(i, action)| {
                matches!(action, Action::EndCallLoan(loan) if loan == consumer).then_some(*i)
            })
            .expect("the actual outer token is removed on return");
        let drop = cleanup.iter().find_map(|(i, action)| {
            matches!(action, Action::Drop(fact) if fact.target() == UnitDropTarget::Named(local)).then_some(*i)
        }).expect("the actual backing owner is dropped on return");
        assert!(*transfer < child && child < drop);
        let parents: Vec<_> = cleanup
            .iter()
            .filter_map(|(i, action)| {
                matches!(action, Action::EndCallLoan(loan) if loan == transported).then_some(*i)
            })
            .collect();
        let [parent] = parents.as_slice() else {
            panic!("exactly one actual transported source retirement: {cleanup:?}");
        };
        assert_eq!(*parent, child + 1);
        assert_eq!(drop, parent + 1);
        #[cfg(feature = "loan-observation-test-support")]
        {
            use crate::ownership_checking::{legacy_ownership_eq, with_loan_observation};
            let off = with_loan_observation(false, || fixture.shared());
            assert!(off.loan_action_observations().is_empty());
            assert!(legacy_ownership_eq(&owned, &off));
        }
    }
}

#[test]
fn integer_return_value_preserves_the_exact_early_owner_retirement() {
    let source = "fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(xs: List<Int>, n: Int): Unit {}
        fun consume(own xs: List<Int>): Unit {}
        fun run(stop: Boolean): Int {
            val xs = listOf(7, 9)
            observe(id(xs), if (stop) { return 0 } else 1)
            consume(xs)
            return 1
        }";
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("int-return-handoff.ko", source, rooted);
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let [retired] = owned.return_borrow_retirements.as_slice() else {
            panic!("one sealed actual return");
        };
        let exit = UnitExpressionId::new(fixture.source(0), fixture.expression(0, "return 0"));
        assert_eq!(retired.exit, exit);
        assert_eq!(
            retired.normal_tail(),
            Some(UnitExpressionId::new(
                fixture.source(0),
                fixture.expression(0, "return 1")
            ))
        );
        assert_eq!(retired.owner_drop.point(), DropPoint::ControlTransfer(exit));
        let [normal] = owned.borrow_call_transports() else {
            panic!("the other path must complete the real consumer");
        };
        assert_eq!(normal.ended_loans(), [&retired.consumer, &retired.source]);
        let root = source.find("val xs").unwrap() + "val ".len();
        assert_eq!(retired.owner_drop.value_origin().start(), root);
    }
}

#[test]
fn integer_return_handoff_does_not_accept_a_computed_return_operand() {
    let source = r#"fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(xs: List<Int>, n: Int): Unit {}
        fun consume(own xs: List<Int>): Unit {}
        fun value(): Int { println("side effect"); return 0 }
        fun run(stop: Boolean): Int {
            val xs = listOf(7, 9)
            observe(id(xs), if (stop) { return value() } else 1)
            consume(xs)
            return 2
        }"#;
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("computed-return-handoff.ko", source, rooted);
        let owned = fixture.shared();
        let [diagnostic] = owned.diagnostics() else {
            panic!("expected only the unchanged continuation rejection");
        };
        assert_eq!(diagnostic.code().to_string(), "L0164");
        assert_eq!(
            fixture.sources.slice(diagnostic.primary_span()),
            Ok("id(xs)")
        );
        assert!(owned.borrow_results().call_uses().is_empty());
        assert!(owned.return_borrow_retirements.is_empty());
    }
}

#[test]
fn factory_with_an_operand_does_not_admit_an_early_handoff() {
    let source = "fun fresh(n: Int): List<Int> = listOf(n, 9)
        fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(xs: List<Int>, n: Int): Unit {}
        fun consume(own xs: List<Int>): Unit {}
        fun run(stop: Boolean): Unit {
            val xs = fresh(7)
            observe(id(xs), if (stop) { return } else 1)
            consume(xs)
        }";
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("factory-with-operand.ko", source, rooted);
        let owned = fixture.shared();
        let [diagnostic] = owned.diagnostics() else {
            panic!("expected only the unchanged continuation rejection");
        };
        assert_eq!(diagnostic.code().to_string(), "L0164");
        assert_eq!(
            fixture.sources.slice(diagnostic.primary_span()),
            Ok("id(xs)")
        );
        assert!(owned.borrow_results().call_uses().is_empty());
        assert!(owned.return_borrow_retirements.is_empty());
    }
}

#[test]
fn early_argument_probe_leaves_neighboring_source_shapes_rejected() {
    for (parameter, body, inner) in [
        (
            "Int",
            "observe(id(xs), if (!stop) { return } else 1)",
            "id(xs)",
        ),
        (
            "Int",
            "observe(id(xs), if (stop) { return } else (1))",
            "id(xs)",
        ),
        (
            "Int",
            "observe(id(xs), if (stop) { val marker = 1; return } else 1)",
            "id(xs)",
        ),
        (
            "Int",
            "observe(id(xs), if (stop) 1 else { val marker = 1; return })",
            "id(xs)",
        ),
        (
            "Long",
            "observe(id(xs), if (stop) { return } else 1L)",
            "id(xs)",
        ),
        (
            "Int",
            "observe(id((xs)), if (stop) { return } else 1)",
            "id((xs))",
        ),
    ] {
        let source = format!(
            "fun id(xs: List<Int>): borrow List<Int> from xs = xs
            fun observe(xs: List<Int>, n: {parameter}): Unit {{}}
            fun consume(own xs: List<Int>): Unit {{}}
            fun run(stop: Boolean): Unit {{ val xs = listOf(7, 9); {body}; consume(xs) }}"
        );
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("neighbor.ko", &source, rooted);
            let baseline = fixture.shared();
            let [diagnostic] = baseline.diagnostics() else {
                panic!("{body}: {:?}", baseline.diagnostics());
            };
            assert_eq!(diagnostic.code().to_string(), "L0164", "{body}");
            assert_eq!(fixture.sources.slice(diagnostic.primary_span()), Ok(inner));
            assert!(baseline.borrow_results().call_uses().is_empty(), "{body}");
            assert!(baseline.borrow_call_transports().is_empty(), "{body}");
            assert!(baseline.return_borrow_retirements.is_empty(), "{body}");
        }
    }
}

#[test]
fn adjacent_handoff_callers_keep_distinct_retirements() {
    use std::collections::BTreeSet;
    let mut source = String::from(
        "fun id(xs: List<Int>): borrow List<Int> from xs = xs
         fun observe(xs: List<Int>, n: Int): Unit {}
         fun consume(own xs: List<Int>): Unit {}",
    );
    let mut callers = Vec::new();
    for index in 0..16 {
        let start = source.len();
        source.push_str(&format!(
            "\nfun caller{index}(stop: Boolean): Unit {{
                val xs = listOf(7)
                observe(id(xs), if (stop) {{ return }} else 1)
                consume(xs)
            }}"
        ));
        callers.push(start..source.len());
    }

    let fixture = Fixture::standard_source("adjacent-handoffs.ko", &source, false);
    let owned = fixture.shared();
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    assert_eq!(owned.return_borrow_retirements.len(), callers.len());

    let expressions = fixture.parsed[0].ast().expressions();
    let mut covered = BTreeSet::new();
    for proof in &owned.return_borrow_retirements {
        let span = |id: UnitExpressionId| {
            assert_eq!(id.source_unit(), fixture.source(0));
            expressions.get(id.expression()).unwrap().span()
        };
        let outer = span(proof.consumer.call());
        let inner = span(proof.source.call());
        let exit = span(proof.exit);
        let caller = callers
            .iter()
            .position(|range| range.contains(&outer.start()))
            .expect("retirement must belong to one generated caller");
        let range = &callers[caller];
        assert!(range.contains(&inner.start()));
        assert!(range.contains(&exit.start()));
        assert!(covered.insert(caller), "exactly one retirement per caller");
    }
}

thread_local! {
    static REGISTRATION_WORK: std::cell::Cell<Option<[usize; 4]>> = const { std::cell::Cell::new(None) };
}

/// Count both index construction and rows registered, not timing or just hits.
pub(in crate::ownership_checking::compilation_unit::dataflow) fn record_registration_work(
    lane: usize,
) {
    REGISTRATION_WORK.with(|slot| {
        if let Some(mut counts) = slot.get() {
            counts[lane] += 1;
            slot.set(Some(counts));
        }
    });
}

fn measure_registration_work(run: impl FnOnce()) -> [usize; 4] {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            REGISTRATION_WORK.with(|slot| slot.set(None));
        }
    }
    REGISTRATION_WORK.with(|slot| assert!(slot.replace(Some([0; 4])).is_none()));
    let _restore = Restore;
    run();
    REGISTRATION_WORK.with(|slot| slot.take().unwrap())
}

#[test]
fn bounded_argument_registrations_and_transports_visit_only_their_actual_rows() {
    fn source(package: &str, count: usize) -> String {
        let mut out = format!(
            r#"package {package}
class Reader(val tag: Int) {{
    fun present(): Int {{ return this.tag }}
}}
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun observe(xs: List<Int>, n: Int): Unit {{
    if (xs.size == 2 && n == 1) {{ println("borrowed") }}
}}
fun consume(own xs: List<Int>): Unit {{
    if (xs.size == 2) {{ println("moved") }}
}}
"#
        );
        for i in 0..count {
            out.push_str(&format!(
                r#"
fun call{i}(stop: Boolean): Unit {{
    val xs = listOf(7, 9)
    observe(id(xs), if (stop) {{ return }} else 1)
    consume(xs)
}}
fun method{i}(reader: Reader): Unit {{
    if (reader.present() == 9) {{ println("reader live") }}
}}
"#
            ));
        }
        out
    }
    let run = |count| {
        let first = source("first", count);
        let second = source("second", count);
        let fixture = Fixture::new(&[("first/source.ko", &first), ("second/source.ko", &second)]);
        measure_registration_work(|| {
            let product = fixture.shared();
            assert!(
                product.diagnostics().is_empty(),
                "{:?}",
                product.diagnostics()
            );
            assert!(product.deferred().is_empty(), "{:?}", product.deferred());
            let mut normal = std::collections::BTreeMap::new();
            for transport in product.borrow_call_transports() {
                let [child, source] = transport.ended_loans();
                assert!(
                    normal
                        .insert((child.call(), child.argument()), [child, source])
                        .is_none()
                );
            }
            assert_eq!(normal.len(), 2 * count);
            assert_eq!(product.return_borrow_retirements.len(), 2 * count);
            for seal in &product.return_borrow_retirements {
                let [child, source] = seal.ended_loans();
                assert_eq!(
                    normal.remove(&(child.call(), child.argument())),
                    Some([child, source])
                );
                assert_eq!(child.target(), source.target());
                assert_eq!(child.call().source_unit(), source.call().source_unit());
                assert_eq!(
                    seal.owner_drop().point(),
                    DropPoint::ControlTransfer(seal.exit())
                );
            }
            assert!(normal.is_empty());
        })
    };
    let zero = run(0);
    let eight = run(8);
    let sixteen = run(16);
    eprintln!(
        "sites/source 0,8,16: [loan rows, receiver rows, exact checker source rows, consumer use rows] {zero:?}, {eight:?}, {sixteen:?}"
    );
    assert_eq!(zero[1..], [0, 0, 0]);
    assert_eq!(
        (eight[3], sixteen[3]),
        (32, 64),
        "one indexing and one lookup visit per actual use"
    );
    for lane in 0..2 {
        assert!(eight[lane] > zero[lane] && sixteen[lane] > eight[lane]);
        assert_eq!(
            sixteen[lane] - eight[lane],
            eight[lane] - zero[lane],
            "lane {lane}"
        );
    }
    assert_eq!(
        (eight[2], sixteen[2]),
        (16, 32),
        "one appended source per real qualified site"
    );
}

#[test]
fn ordinary_pending_loan_registration_work_is_linear_across_sources() {
    for count in [8, 16] {
        let texts = (0..count).map(|index| {
            let package = format!("p{index:02}");
            let source = format!(
                "package {package}\nfun inspect(item: String): Unit {{}}\nfun run(): Unit {{ val owner = \"kept\"; inspect(owner) }}"
            );
            (format!("{package}/source.ko"), source)
        }).collect::<Vec<_>>();
        for reversed in [false, true] {
            let mut inputs = texts
                .iter()
                .map(|(path, code)| (path.as_str(), code.as_str()))
                .collect::<Vec<_>>();
            if reversed {
                inputs.reverse();
            }
            let fixture = Fixture::new(&inputs);
            let work = measure_registration_work(|| {
                let owned = fixture.shared();
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
                assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
                let owned = owned.validate().expect("ordinary validated ownership");
                let facts = owned.ownership();
                assert_eq!(facts.loans().len(), count);
                assert_eq!(facts.direct_call_loan_ends().len(), count);
                let mut calls = std::collections::BTreeSet::new();
                let mut targets = std::collections::BTreeSet::new();
                for i in 0..count {
                    let unit = fixture.source(i);
                    let call = UnitExpressionId::new(unit, fixture.expression(i, "inspect(owner)"));
                    let operand = UnitExpressionId::new(unit, fixture.expression(i, "owner"));
                    let root = fixture.symbol(i, "owner");
                    let [loan] = facts
                        .loans()
                        .iter()
                        .filter(|loan| loan.call() == call)
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("unique actual qualified loan");
                    };
                    assert_eq!(loan.argument(), operand);
                    assert_eq!(loan.kind(), LoanKind::Shared);
                    assert!(
                        matches!(loan.target(), LoanTarget::Place(place) if place.is_root() && place.root() == root)
                    );
                    let [end] = facts
                        .direct_call_loan_ends()
                        .iter()
                        .filter(|row| row.loan() == loan)
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("unique actual loan end");
                    };
                    assert_eq!(end.point(), DropPoint::CallReturn(call));
                    assert_eq!(end.preceding_drops(), 0);
                    assert_eq!(end.preceding_call_loan_ends(), 0);
                    assert!(calls.insert(call));
                    assert!(targets.insert(root));
                }
                assert_eq!(
                    calls
                        .iter()
                        .map(|call| call.expression().index())
                        .collect::<std::collections::BTreeSet<_>>()
                        .len(),
                    1,
                    "coincident bare AST IDs must never cross source contexts"
                );
            });
            eprintln!(
                "ordinary loan registration row visits at {count} sources, reversed={reversed}: {}",
                work[0]
            );
            assert_eq!(
                work[0],
                2 * count,
                "one index and one actual lookup visit per local row"
            );
        }
    }
}

#[test]
fn ordinary_pending_receiver_registration_work_is_linear_across_sources() {
    use crate::{
        ownership_checking::{UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget},
        type_checking::UnitCallReceiverOrigin,
    };
    for count in [8, 16] {
        let texts = (0..count).map(|index| {
            let package = format!("p{index:02}");
            let source = format!(
                "package {package}\nclass Reader {{ fun read(): Int = 1 }}\nfun run(own node: Reader): Unit {{ node.read() }}"
            );
            (format!("{package}/source.ko"), source)
        }).collect::<Vec<_>>();
        for reversed in [false, true] {
            let mut inputs = texts
                .iter()
                .map(|(path, code)| (path.as_str(), code.as_str()))
                .collect::<Vec<_>>();
            if reversed {
                inputs.reverse();
            }
            let fixture = Fixture::new(&inputs);
            let work = measure_registration_work(|| {
                let owned = fixture.shared();
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
                assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
                let owned = owned
                    .validate()
                    .expect("ordinary validated receiver ownership");
                let facts = owned.ownership();
                let receivers = facts.receiver_facts();
                let ends = facts.receiver_call_return_ends();
                assert_eq!((receivers.len(), ends.len()), (count, count));
                for (fact, end) in receivers.iter().zip(ends) {
                    assert_eq!(fact, end.receiver(), "original publication order");
                    assert_eq!(end.point(), DropPoint::CallReturn(fact.call()));
                }
                let mut qualified = std::collections::BTreeSet::new();
                let mut local_ids = std::collections::BTreeSet::new();
                let mut targets = std::collections::BTreeSet::new();
                for i in 0..count {
                    let unit = fixture.source(i);
                    let call = UnitExpressionId::new(unit, fixture.expression(i, "node.read()"));
                    let operand = UnitExpressionId::new(unit, fixture.expression(i, "node"));
                    let root = fixture.symbol(i, "node");
                    let [receiver] = receivers
                        .iter()
                        .filter(|row| row.call() == call)
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("unique genuine source-qualified receiver row");
                    };
                    assert_eq!(receiver.kind(), UnitReceiverOwnershipKind::SharedLoan);
                    assert_eq!(
                        receiver.source(),
                        UnitCallReceiverOrigin::Expression(operand)
                    );
                    assert!(
                        matches!(receiver.target(), UnitReceiverOwnershipTarget::Place(place)
                        if place.is_root() && place.root() == root)
                    );
                    assert!(qualified.insert(call));
                    assert!(targets.insert(root));
                    local_ids.insert(call.expression().index());
                }
                assert_eq!(
                    local_ids.len(),
                    1,
                    "same bare AST call ID must remain source qualified"
                );
            });
            eprintln!(
                "ordinary receiver registration row visits at {count} sources, reversed={reversed}: {}",
                work[1]
            );
            assert_eq!(
                work[1],
                2 * count,
                "one index and one real lookup per receiver row"
            );
        }
    }
}
