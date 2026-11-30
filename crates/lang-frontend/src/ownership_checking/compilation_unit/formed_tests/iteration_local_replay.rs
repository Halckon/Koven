use super::*;
use crate::{
    diagnostic::DiagnosticDetail,
    ownership_checking::{
        UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction,
        UnitIterationExitKind,
    },
    type_checking::UnitExpressionId,
};

// SPEC-0363 / ADR-0034: the Single test retained each iteration-local xs
// after its scope, then treated its owner as a valid source for the next round.
// The real backedge and continue both leave the declaration's lexical scope.
fn legacy(transfer: &str) -> String {
    format!(
        "fun read(xs: List<Int>) {{}}\nfun run(flags: List<Boolean>) {{
            var f: () -> Unit = {{}}
            var g: () -> Unit = {{}}
            for (_ in flags) {{
                val prior = f
                val xs = listOf(1)
                block {{ g = prior }}
                block {{ f = ({{ read(xs) }}) }}
                {transfer}
            }}
            val first = g()
            val second = f()
        }}"
    )
}

#[test]
fn exact_iteration_local_replay_rejects_both_lexical_exits() {
    for (transfer, bytes) in [("", 403), ("continue", 411)] {
        let text = legacy(transfer);
        assert_eq!(text.len(), bytes);
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("iteration-local-replay.ko", &text, rooted);
            let facts = fixture.shared();
            let [diagnostic] = facts.diagnostics() else {
                panic!("exactly one lexical escape: {:?}", facts.diagnostics());
            };
            assert_eq!(diagnostic.code().to_string(), "L0135");
            let primary = diagnostic.primary_span();
            assert_eq!(fixture.sources.slice(primary), Ok("xs"));
            assert_eq!(primary.start(), 297);
            let [DiagnosticDetail::Label(declaration)] = diagnostic.details() else {
                panic!("one actual per-round declaration");
            };
            assert_eq!(fixture.sources.slice(declaration.span()), Ok("xs"));
            assert_eq!(declaration.span().start(), 210);
            assert!(facts.deferred().is_empty());
            assert!(facts.iterations().is_empty());
            assert!(facts.drops().is_empty());
            assert!(facts.loans().is_empty());
            assert!(facts.direct_call_loan_ends().is_empty());
            assert!(facts.validate().is_err());
        }
    }
}

// The preserved Single oracle used this exact source, without the extra
// blank-line separator of the earlier fallthrough/continue replay fixtures.
#[test]
fn exact_prior_current_ownership_contract_rejects_iteration_local_escape() {
    let text = r#"fun read(xs: List<Int>) {}
fun run(flags: List<Boolean>) {
            var f: () -> Unit = {}
            var g: () -> Unit = {}
            for (_ in flags) {
                val prior = f
                val xs = listOf(1)
                block { g = prior }
                block { f = ({ read(xs) }) }
            }
            val first = g()
            val second = f()
        }"#;
    assert_eq!(text.len(), 386);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("prior-current-local-escape.ko", text, rooted);
        let facts = fixture.shared();
        let [diagnostic] = facts.diagnostics() else {
            panic!("exactly one lexical escape: {:?}", facts.diagnostics());
        };
        assert_eq!(diagnostic.code().to_string(), "L0135");
        let primary = diagnostic.primary_span();
        assert_eq!(fixture.sources.slice(primary), Ok("xs"));
        assert_eq!(primary.start(), 297);
        let [DiagnosticDetail::Label(declaration)] = diagnostic.details() else {
            panic!("one actual per-round declaration");
        };
        assert_eq!(fixture.sources.slice(declaration.span()), Ok("xs"));
        assert_eq!(declaration.span().start(), 210);
        assert!(facts.deferred().is_empty());
        assert!(facts.iterations().is_empty());
        assert!(facts.drops().is_empty());
        assert!(facts.loans().is_empty());
        assert!(facts.direct_call_loan_ends().is_empty());
        assert!(facts.validate().is_err());
    }
}

#[test]
fn exact_iteration_local_replay_allows_same_round_transfer_and_retirement() {
    for transfer in ["", "continue"] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\nfun run(flags: List<Boolean>) {{
            for (_ in flags) {{
                val xs = listOf(1)
                val f: () -> Unit = {{ read(xs) }}
                val g = f
                val used = g()
                {transfer}
            }}
        }}"
        );
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("iteration-local-consume.ko", &text, rooted);
            let facts = fixture.shared();
            assert!(
                facts.diagnostics().is_empty(),
                "{transfer}: {:?}",
                facts.diagnostics()
            );
            assert!(
                facts.deferred().is_empty(),
                "{transfer}: {:?}",
                facts.deferred()
            );
            assert!(facts.clone().validate().is_ok());
            let [plan] = facts.iterations() else {
                panic!("one actual sequential provider");
            };
            assert!(plan.exits().iter().any(|exit| match exit.kind() {
                UnitIterationExitKind::Continue(_) => transfer == "continue",
                UnitIterationExitKind::Fallthrough => transfer.is_empty(),
                _ => false,
            }));
            let raw = fixture.dataflow(&fixture.parts(&facts));
            let id =
                |source| UnitExpressionId::new(fixture.source(0), fixture.expression(0, source));
            let capture = id("{ read(xs) }");
            let call = id("g()");
            let g = fixture.local(0, "g");
            let f = fixture.local(0, "f");
            let [descriptor] = facts.captures() else {
                panic!("one actual closure formation");
            };
            assert_eq!(descriptor.lambda(), capture);
            let UnitClosureCaptureSource::Symbol(xs) = descriptor.source() else {
                panic!("capture original iteration local");
            };
            let scope = fixture.names.names().source_units()[xs.source_unit().index()].resolution();
            let span = scope.symbols()[xs.symbol().index()].span();
            assert_eq!(fixture.sources.slice(span), Ok("xs"));
            assert_eq!(span.start(), text.find("val xs").unwrap() + "val ".len());
            assert_eq!(facts.call_may_dispatch(call), Some(true));
            let point = UnitDropPoint::CallReturn(call);
            let drops=raw.drops.iter().filter(|row|matches!(row.target(),UnitDropTarget::Named(target) if [g,f,xs].contains(&target)))
                .map(|row|(row.point(),row.target())).collect::<Vec<_>>();
            assert_eq!(
                drops,
                [
                    (point, UnitDropTarget::Named(g)),
                    (point, UnitDropTarget::Named(xs))
                ]
            );
            let ends = raw
                .iteration_loan_ends
                .iter()
                .filter_map(|(point, action)| {
                    matches!(action, UnitIterationCleanupAction::EndCaptureLoan { .. })
                        .then_some((*point, action.clone()))
                })
                .collect::<Vec<_>>();
            assert_eq!(
                ends,
                [(
                    point,
                    UnitIterationCleanupAction::EndCaptureLoan {
                        closure: capture,
                        source: descriptor.source()
                    }
                )]
            );
        }
    }
}

fn sibling_legacy([first, second]: [&str; 2]) -> String {
    format!(
        "fun read(xs: List<Int>) {{}}\nfun run(flags: List<Boolean>) {{
            var f: () -> Unit = {{}}
            var g: () -> Unit = {{}}
            for (_ in flags) {{
                val xs = listOf(1)
                block {{ f = ({{ read(xs) }}) }}
                block {{ g = ({{ read(xs) }}) }}
                break
            }}
            val first = {first}()
            val second = {second}()
        }}"
    )
}

#[test]
fn exact_iteration_local_siblings_reject_both_escaping_loans() {
    for order in [["f", "g"], ["g", "f"]] {
        let source = sibling_legacy(order);
        let declaration_offset = source.find("val xs").unwrap() + "val ".len();
        let captures = source
            .match_indices("read(xs)")
            .map(|(offset, _)| offset + "read(".len())
            .collect::<Vec<_>>();
        assert_eq!(captures.len(), 2);
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("sibling-local-escape.ko", &source, rooted);
            let facts = fixture.shared();
            let mut primaries = Vec::new();
            for diagnostic in facts.diagnostics() {
                assert_eq!(diagnostic.code().to_string(), "L0135");
                let primary = diagnostic.primary_span();
                assert_eq!(fixture.sources.slice(primary), Ok("xs"));
                primaries.push(primary.start());
                let [DiagnosticDetail::Label(declaration)] = diagnostic.details() else {
                    panic!("actual shared source declaration");
                };
                assert_eq!(fixture.sources.slice(declaration.span()), Ok("xs"));
                assert_eq!(declaration.span().start(), declaration_offset);
            }
            primaries.sort_unstable();
            assert_eq!(primaries, captures, "{order:?}, rooted={rooted}");
            assert!(facts.deferred().is_empty());
            assert!(facts.iterations().is_empty());
            assert!(facts.drops().is_empty());
            assert!(facts.loans().is_empty());
            assert!(facts.direct_call_loan_ends().is_empty());
            assert!(facts.validate().is_err());
        }
    }
}

#[test]
fn exact_iteration_local_siblings_allow_either_same_round_retirement_order() {
    for [first, last] in [["f", "g"], ["g", "f"]] {
        let source = format!(
            "fun read(items: List<Int>) {{}}\nfun run(flags: List<Boolean>) {{
            for (_ in flags) {{
                val xs = listOf(1)
                val f: () -> Unit = {{ read(xs) }}
                val g: () -> Unit = {{ read( xs ) }}
                val left = {first}()
                val right = {last}()
                break
            }}
        }}"
        );
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("sibling-local-consume.ko", &source, rooted);
            let facts = fixture.shared();
            assert!(facts.diagnostics().is_empty(), "{:?}", facts.diagnostics());
            assert!(facts.deferred().is_empty(), "{:?}", facts.deferred());
            assert!(facts.clone().validate().is_ok());
            let [plan] = facts.iterations() else {
                panic!("one actual iteration provider");
            };
            assert!(
                plan.exits()
                    .iter()
                    .any(|exit| matches!(exit.kind(), UnitIterationExitKind::Break(_)))
            );
            let id =
                |source| UnitExpressionId::new(fixture.source(0), fixture.expression(0, source));
            let f = fixture.local(0, "f");
            let g = fixture.local(0, "g");
            let xs = fixture.local(0, "xs");
            let f_formation = id("{ read(xs) }");
            let g_formation = id("{ read( xs ) }");
            let [one, two] = facts.captures() else {
                panic!("two actual closure formations");
            };
            assert_eq!(one.source(), UnitClosureCaptureSource::Symbol(xs));
            assert_eq!(two.source(), one.source());
            let expected_formations = [f_formation, g_formation];
            let actual_formations = [one.lambda(), two.lambda()];
            for expected in expected_formations {
                assert!(actual_formations.contains(&expected));
            }
            let first_call = if first == "f" { id("f()") } else { id("g()") };
            let last_call = if last == "f" { id("f()") } else { id("g()") };
            let (first_owner, second_owner, first_formation, second_formation) = if first == "f" {
                (f, g, f_formation, g_formation)
            } else {
                (g, f, g_formation, f_formation)
            };
            let first_point = UnitDropPoint::CallReturn(first_call);
            let second_point = UnitDropPoint::CallReturn(last_call);
            assert_eq!(facts.call_may_dispatch(first_call), Some(true));
            assert_eq!(facts.call_may_dispatch(last_call), Some(true));
            let raw = fixture.dataflow(&fixture.parts(&facts));
            let drops = raw.drops.iter()
                .filter(|row|matches!(row.target(), UnitDropTarget::Named(target) if [f, g, xs].contains(&target)))
                .map(|row|(row.point(), row.target())).collect::<Vec<_>>();
            assert_eq!(
                drops,
                [
                    (first_point, UnitDropTarget::Named(first_owner)),
                    (second_point, UnitDropTarget::Named(second_owner)),
                    (second_point, UnitDropTarget::Named(xs))
                ]
            );
            let ends = raw
                .iteration_loan_ends
                .iter()
                .filter_map(|(point, action)| {
                    matches!(action, UnitIterationCleanupAction::EndCaptureLoan { .. })
                        .then_some((*point, action.clone()))
                })
                .collect::<Vec<_>>();
            assert_eq!(
                ends,
                [
                    (
                        first_point,
                        UnitIterationCleanupAction::EndCaptureLoan {
                            closure: first_formation,
                            source: one.source()
                        }
                    ),
                    (
                        second_point,
                        UnitIterationCleanupAction::EndCaptureLoan {
                            closure: second_formation,
                            source: one.source()
                        }
                    )
                ]
            );
        }
    }
}

#[test]
fn exact_sibling_wrapper_cannot_hold_two_iteration_local_loans_after_break() {
    // The later owning wrapper does not extend either child's lexical source.
    const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun run(flags: List<Boolean>) {\nvar g: () -> Unit = {}\nvar h: () -> Unit = {}\nfor (_ in flags) { val xs = listOf(1)\nblock { g = ({ read(xs) }) }\nblock { h = ({ read(xs) }) }\nbreak }\nval f: move () -> Unit = move { val first = g()\nval second = h() }\nval used = f() }";
    assert_eq!(ORIGINAL.len(), 292);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("sibling-wrapper-escape.ko", ORIGINAL, rooted);
        let facts = fixture.shared();
        let mut actual = Vec::new();
        for error in facts.diagnostics() {
            assert_eq!(error.code().to_string(), "L0135");
            let primary = error.primary_span();
            assert_eq!(fixture.sources.slice(primary), Ok("xs"));
            actual.push((primary.start(), primary.end()));
            let [DiagnosticDetail::Label(declaration)] = error.details() else {
                panic!("actual loop-local shared source declaration");
            };
            let binder = declaration.span();
            assert_eq!((binder.start(), binder.end()), (128, 130));
            assert_eq!(fixture.sources.slice(binder), Ok("xs"));
        }
        actual.sort_unstable();
        assert_eq!(actual, [(163, 165), (192, 194)], "rooted={rooted}");
        assert!(facts.deferred().is_empty());
        assert!(facts.captures().is_empty());
        assert!(facts.iterations().is_empty());
        assert!(facts.drops().is_empty());
        assert!(facts.loans().is_empty());
        assert!(facts.direct_call_loan_ends().is_empty());
        assert!(facts.value_deliveries().is_empty());
        assert!(facts.validate().is_err());
    }
}

#[test]
fn exact_marker_slot_one_contract_rejects_indirect_iteration_local_escape() {
    // The moved child still borrows its lexical xs; moving the child into the
    // wrapper cannot extend that local owner's lifetime beyond Fallthrough.
    const SOURCE: &str = r#"fun read(xs: List<Int>) {}
fun run(flags: List<Int>) {
            var f: move () -> Unit = move {}
            for (_ in flags) {
                val marker = 1
                val xs = listOf(1)
                val g: () -> Unit = { read(xs) }
                f = move { val keep = marker
val ignored = g() }
            }
            val used = f()
        }"#;
    assert_eq!(SOURCE.len(), 361);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("marker-slot-one-original.ko", SOURCE, rooted);
        let facts = fixture.shared();
        let [error] = facts.diagnostics() else {
            panic!("{rooted}: {:?}", facts.diagnostics());
        };
        assert_eq!(error.code().to_string(), "L0135");
        assert_eq!(fixture.sources.slice(error.primary_span()), Ok("xs"));
        assert_eq!(
            error.primary_span().start(),
            SOURCE.find("read(xs) }").unwrap() + 5
        );
        let [DiagnosticDetail::Label(label)] = error.details() else {
            panic!("one true per-round declaration");
        };
        assert_eq!(fixture.sources.slice(label.span()), Ok("xs"));
        assert_eq!(label.span().start(), SOURCE.find("val xs =").unwrap() + 4);
        assert!(facts.deferred().is_empty() && facts.iterations().is_empty());
        assert!(facts.drops().is_empty() && facts.value_deliveries().is_empty());
        assert!(facts.validate().is_err());
    }
}
