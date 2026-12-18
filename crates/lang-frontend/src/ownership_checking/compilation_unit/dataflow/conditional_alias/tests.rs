use super::*;
use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

const ORIGINAL: &str = "fun read(xs: List<Int>) {}\nfun invoke(f: () -> Unit) { val used = f() }\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { val f: () -> Unit = if (flag) ({ read(xs) }) else ({ read(ys) })\nval chosen = f\nval used = chosen() }";

#[test]
fn original_conditional_alias_retires_the_actual_moved_lineage() {
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("conditional-alias.ko", ORIGINAL, rooted);
        let shared = fixture.shared();
        assert!(shared.clone().validate().is_ok());
        let raw = fixture.dataflow(&fixture.parts(&shared));
        assert!(raw.deferred.is_empty(), "{:?}", raw.deferred);
        let [receipt] = raw.conditional_aliases.as_slice() else {
            panic!(
                "actual formation, move, and terminal retirement expected, rooted={rooted}; raw drops={:?}",
                raw.drops
            );
        };
        let witness = &receipt.witness;
        let id = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        assert_eq!(
            witness.site.split,
            id("if (flag) ({ read(xs) }) else ({ read(ys) })")
        );
        assert_eq!(witness.site.call, id("chosen()"));
        let source = fixture.source(0);
        let resolution = fixture.names.names().source_units()[source.index()].resolution();
        let original_binding = resolution
            .symbols()
            .iter()
            .find(|symbol| symbol.name() == "f" && symbol.kind() == SymbolKind::Variable)
            .unwrap();
        assert_eq!(
            witness.site.initial,
            UnitSymbolId::new(source, original_binding.id())
        );
        assert_eq!(witness.site.chosen, fixture.local(0, "chosen"));
        assert_eq!(
            fixture.sources.slice(witness.site.alias.unwrap().1),
            Ok("f")
        );
        for ((arm, loan), (expression, source)) in witness
            .site
            .arms
            .iter()
            .zip(&witness.loans)
            .zip([("{ read(xs) }", "xs"), ("{ read(ys) }", "ys")])
        {
            assert_eq!(arm.formation, id(expression));
            assert_eq!(loan.owner, ActiveLoanOwner::Closure(arm.formation));
            assert_eq!(fixture.sources.slice(loan.origin), Ok(source));
            assert!(
                matches!(&loan.target, ActiveLoanTarget::Place(place) if place.root() == arm.source)
            );
        }
        use crate::ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        };
        let returned = UnitDropPoint::CallReturn(witness.site.call);
        assert_eq!(receipt.flat_chosen.point(), returned);
        assert_eq!(
            receipt.flat_chosen.target(),
            UnitDropTarget::Named(witness.site.chosen)
        );
        assert_eq!(
            raw.drops
                .iter()
                .filter(|row| **row == receipt.flat_chosen)
                .count(),
            1
        );
        for (index, ((rows, actions), (selected, capture))) in receipt
            .branch_exits
            .iter()
            .zip(&receipt.arms)
            .zip(witness.site.arms.iter().zip(&witness.loans))
            .enumerate()
        {
            let skipped = &witness.site.arms[1 - index];
            for arm in [selected, skipped] {
                let row = rows
                    .iter()
                    .find(|row| row.target() == UnitDropTarget::Named(arm.source))
                    .unwrap();
                assert_eq!(
                    row.point(),
                    UnitDropPoint::BranchExit {
                        control: witness.site.split,
                        branch: index
                    }
                );
                assert_eq!(raw.drops.iter().filter(|fact| *fact == row).count(), 1);
            }
            let [
                Action::EndCaptureLoan { closure, source },
                Action::Drop(environment),
                Action::Drop(backing),
            ] = actions
            else {
                panic!("selected capture closes before the two scoped drops");
            };
            assert_eq!(*closure, selected.formation);
            assert_eq!(*source, UnitClosureCaptureSource::Symbol(selected.source));
            assert_eq!(capture.owner, ActiveLoanOwner::Closure(*closure));
            assert_eq!(*environment, receipt.flat_chosen);
            assert_eq!(backing.point(), returned);
            assert_eq!(backing.target(), UnitDropTarget::Named(selected.source));
            assert!(!raw.drops.contains(backing));
        }
        // The later two-dispatch contract keeps the same capture live
        // through the first call and retires it only after the second.
        let twice = ORIGINAL.replace(
            "val used = chosen()",
            "val used = chosen()\nval again = chosen()",
        );
        let fixture = Fixture::standard_source("conditional-alias-twice.ko", &twice, rooted);
        let shared = fixture.shared();
        assert!(shared.clone().validate().is_ok());
        let raw = fixture.dataflow(&fixture.parts(&shared));
        let [twice_receipt] = raw.conditional_aliases.as_slice() else {
            panic!("one two-dispatch capture receipt");
        };
        let witness = &twice_receipt.witness;
        let (_, prefix) = witness.site.prefix.expect("real first dispatch");
        let terminal = witness.site.call;
        assert_ne!(prefix, terminal);
        assert_eq!(prefix.source_unit(), fixture.source(0));
        assert_eq!(terminal.source_unit(), fixture.source(0));
        assert_eq!(witness.site.chosen, fixture.local(0, "chosen"));
        for (id, local) in [(prefix, "val used = "), (terminal, "val again = ")] {
            let span = fixture.parsed[0]
                .ast()
                .expressions()
                .get(id.expression())
                .unwrap()
                .span();
            assert_eq!(fixture.sources.slice(span), Ok("chosen()"));
            assert_eq!(span.start(), twice.rfind(local).unwrap() + local.len());
        }
        assert!(
            !raw.drops
                .iter()
                .any(|row| row.point() == UnitDropPoint::CallReturn(prefix))
        );
        let returned = UnitDropPoint::CallReturn(terminal);
        assert_eq!(twice_receipt.flat_chosen.point(), returned);
        assert_eq!(
            twice_receipt.flat_chosen.target(),
            UnitDropTarget::Named(witness.site.chosen)
        );
        for (arm, actions) in witness.site.arms.iter().zip(&twice_receipt.arms) {
            let [
                Action::EndCaptureLoan { closure, source },
                Action::Drop(environment),
                Action::Drop(backing),
            ] = actions
            else {
                panic!("one terminal capture retirement per alternative");
            };
            assert_eq!(*closure, arm.formation);
            assert_eq!(*source, UnitClosureCaptureSource::Symbol(arm.source));
            assert_eq!(*environment, twice_receipt.flat_chosen);
            assert_eq!(backing.point(), returned);
            assert_eq!(backing.target(), UnitDropTarget::Named(arm.source));
        }
        for invalid in [
            ORIGINAL.replace("read(ys)", "read(xs)"),
            ORIGINAL.replace("val chosen = f", "var chosen = f"),
            ORIGINAL.replace("val chosen = f", "val spare = 0\nval chosen = f"),
        ] {
            let fixture =
                Fixture::standard_source("conditional-alias-negative.ko", &invalid, rooted);
            let shared = fixture.shared();
            let raw = fixture.dataflow(&fixture.parts(&shared));
            assert!(raw.conditional_aliases.is_empty(), "{invalid}");
        }
    }
}
#[test]
fn original_conditional_alias_borrow_view_retires_before_the_selected_capture() {
    let text = ORIGINAL.replace("val used = chosen()", "val used = invoke(chosen)");
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("conditional-alias-view.ko", &text, rooted);
        let shared = fixture.shared();
        assert!(shared.clone().validate().is_ok());
        let raw = fixture.dataflow(&fixture.parts(&shared));
        assert!(raw.deferred.is_empty());
        let [receipt] = raw.conditional_aliases.as_slice() else {
            panic!(
                "actual chosen view and retirement, rooted={rooted}: {:?}",
                raw.drops
            );
        };
        let witness = &receipt.witness;
        assert_eq!(receipt.view_end.as_ref(), witness.view.as_ref());
        let id = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        assert_eq!(witness.site.call, id("invoke(chosen)"));
        assert_eq!(witness.site.view_operand, Some(id("chosen")));
        let fact = witness.view.as_ref().unwrap();
        assert_eq!(fact.kind(), LoanKind::Shared);
        assert_eq!(fact.call(), witness.site.call);
        assert_eq!(Some(fact.argument()), witness.site.view_operand);
        assert_eq!(raw.loans.iter().filter(|row| *row == fact).count(), 1);
        assert!(
            matches!(fact.target(), UnitLoanTarget::Place(place) if place.root() == witness.site.chosen && place.is_root())
        );
        assert_eq!(
            witness
                .loans
                .each_ref()
                .map(|loan| fixture.sources.slice(loan.origin).unwrap()),
            ["xs", "ys"]
        );
        use crate::ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        };
        let point = UnitDropPoint::CallReturn(witness.site.call);
        assert_eq!(receipt.flat_chosen.point(), point);
        assert_eq!(
            receipt.flat_chosen.target(),
            UnitDropTarget::Named(witness.site.chosen)
        );
        assert_eq!(
            raw.drops
                .iter()
                .filter(|row| **row == receipt.flat_chosen)
                .count(),
            1
        );
        for (index, (arm, plan)) in witness.site.arms.iter().zip(&receipt.arms).enumerate() {
            let [
                Action::EndCaptureLoan { closure, source },
                Action::Drop(chosen),
                Action::Drop(backing),
            ] = plan
            else {
                panic!("expected exact capture teardown after the real view end");
            };
            assert_eq!(*closure, arm.formation);
            assert_eq!(*source, UnitClosureCaptureSource::Symbol(arm.source));
            assert_eq!(*chosen, receipt.flat_chosen);
            assert_eq!(backing.point(), point);
            assert_eq!(backing.target(), UnitDropTarget::Named(arm.source));
            assert!(!raw.drops.contains(backing));
            let unselected = witness.site.arms[1 - index].source;
            assert!(receipt.branch_exits[index].iter().any(|row| {
                row.target() == UnitDropTarget::Named(unselected)
                    && row.point()
                        == UnitDropPoint::BranchExit {
                            control: witness.site.split,
                            branch: index,
                        }
                    && raw.drops.contains(row)
            }));
        }
        for invalid in [
            text.replace("read(ys)", "read(xs)"),
            text.replace(
                "val used = invoke(chosen)",
                "val used = invoke(chosen)\nval again = invoke(chosen)",
            ),
            text.replace("val chosen = f", "var chosen = f"),
        ] {
            let fixture =
                Fixture::standard_source("conditional-alias-view-negative.ko", &invalid, rooted);
            let shared = fixture.shared();
            let raw = fixture.dataflow(&fixture.parts(&shared));
            assert!(raw.conditional_aliases.is_empty());
        }
    }
}
#[test]
fn direct_conditional_holder_requires_two_live_origins_and_one_terminal_view() {
    let text = ORIGINAL.replace(
        "val chosen = f\nval used = chosen()",
        "val used = invoke(f)",
    );
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("direct-view.ko", &text, rooted);
        let shared = fixture.shared();
        assert!(shared.clone().validate().is_ok());
        let raw = fixture.dataflow(&fixture.parts(&shared));
        assert!(raw.deferred.is_empty());
        let [receipt] = raw.conditional_aliases.as_slice() else {
            panic!(
                "expected a direct view and two concrete arms: {:?}",
                raw.drops
            );
        };
        let site = &receipt.witness.site;
        assert_eq!(site.initial, site.chosen);
        assert!(site.alias.is_none() && site.prefix.is_none());
        let view = receipt.view_end.as_ref().expect("real view end");
        assert_eq!(view.call(), site.call);
        assert_eq!(view.kind(), LoanKind::Shared);
        assert!(
            matches!(view.target(), UnitLoanTarget::Place(p) if p.is_root() && p.root() == site.initial)
        );
        assert_eq!(
            receipt
                .witness
                .loans
                .each_ref()
                .map(|l| fixture.sources.slice(l.origin).unwrap()),
            ["xs", "ys"]
        );
        for invalid in [
            text.replace("read(ys)", "read(xs)"),
            text.replace("val f:", "var f:"),
            text.replace(
                "val used = invoke(f)",
                "if (flag) { return }\nval used = invoke(f)",
            ),
            text.replace(
                "val used = invoke(f)",
                "val used = invoke(f)\nval again = invoke(f)",
            ),
        ] {
            let other = Fixture::standard_source("direct-view-negative.ko", &invalid, rooted);
            let shared = other.shared();
            assert!(
                other
                    .dataflow(&other.parts(&shared))
                    .conditional_aliases
                    .is_empty(),
                "{invalid}"
            );
        }
    }
}

#[test]
fn direct_conditional_holder_does_not_escape_after_synchronous_use() {
    let text = ORIGINAL
        .replace("flag: Boolean) {", "flag: Boolean): () -> Unit {")
        .replace(
            "val chosen = f\nval used = chosen()",
            "val used = invoke(f)\nreturn f",
        );
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("direct-view-escape.ko", &text, rooted);
        let shared = fixture.shared();
        let raw = fixture.dataflow(&fixture.prepublication_parts());
        let codes: Vec<_> = shared
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect();
        assert_eq!(
            codes,
            ["L0137"],
            "rooted={rooted}: {:?}",
            shared.diagnostics()
        );
        assert!(raw.conditional_aliases.is_empty(), "rooted={rooted}");
    }
}

#[test]
fn original_conditional_alias_when_observes_its_two_actual_entries() {
    const IF: &str = "if (flag) ({ read(xs) }) else ({ read(ys) })";
    const WHEN: &str = "when { flag -> ({ read(xs) })\nelse -> ({ read(ys) }) }";
    let text = ORIGINAL.replace(IF, WHEN);
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("conditional-alias-when.ko", &text, rooted);
        let shared = fixture.shared();
        assert!(shared.clone().validate().is_ok());
        let raw = fixture.dataflow(&fixture.parts(&shared));
        assert!(raw.deferred.is_empty(), "{:?}", raw.deferred);
        let [receipt] = raw.conditional_aliases.as_slice() else {
            panic!(
                "scoped cleanup of both actual when entries, rooted={rooted}: {:?}",
                raw.drops
            );
        };
        let witness = &receipt.witness;
        let id = |text| UnitExpressionId::new(fixture.source(0), fixture.expression(0, text));
        assert_eq!(witness.site.split, id(WHEN));
        assert_eq!(witness.site.when_condition, Some(id("flag")));
        assert_eq!(witness.site.call, id("chosen()"));
        assert!(witness.view.is_none());
        use crate::ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        };
        let returned = UnitDropPoint::CallReturn(witness.site.call);
        assert_eq!(receipt.flat_chosen.point(), returned);
        assert_eq!(
            receipt.flat_chosen.target(),
            UnitDropTarget::Named(witness.site.chosen)
        );
        assert_eq!(
            raw.drops
                .iter()
                .filter(|row| **row == receipt.flat_chosen)
                .count(),
            1
        );
        for (index, (formation, root)) in [("{ read(xs) }", "xs"), ("{ read(ys) }", "ys")]
            .into_iter()
            .enumerate()
        {
            let arm = &witness.site.arms[index];
            let skipped = &witness.site.arms[1 - index];
            assert_eq!(arm.formation, id(formation));
            assert_eq!(fixture.sources.slice(arm.origin), Ok(root));
            let point = UnitDropPoint::BranchExit {
                control: witness.site.split,
                branch: index,
            };
            for source in [arm.source, skipped.source] {
                let rows = receipt.branch_exits[index]
                    .iter()
                    .filter(|row| row.target() == UnitDropTarget::Named(source))
                    .collect::<Vec<_>>();
                let [row] = rows.as_slice() else {
                    panic!("one flat row per origin");
                };
                assert_eq!(row.point(), point);
                assert_eq!(raw.drops.iter().filter(|flat| *flat == *row).count(), 1);
            }
            let [
                Action::EndCaptureLoan { closure, source },
                Action::Drop(environment),
                Action::Drop(backing),
            ] = receipt.arms[index].as_slice()
            else {
                panic!("selected when cleanup must own exactly three ordered actions");
            };
            assert_eq!(*closure, arm.formation);
            assert_eq!(*source, UnitClosureCaptureSource::Symbol(arm.source));
            assert_eq!(*environment, receipt.flat_chosen);
            assert_eq!(backing.point(), returned);
            assert_eq!(backing.target(), UnitDropTarget::Named(arm.source));
            assert!(!raw.drops.contains(backing));
        }
        for invalid in [
            text.replace("read(ys)", "read(xs)"),
            text.replace("val used = chosen()", "val used = invoke(chosen)"),
            text.replace("flag ->", "true ->"),
            text.replace("flag ->", "flag, true ->"),
            text.replace("when { flag ->", "when (flag) { true ->"),
            text.replace("else ->", "false -> ({ read(ys) })\nelse ->"),
        ] {
            let fixture =
                Fixture::standard_source("conditional-alias-when-negative.ko", &invalid, rooted);
            let shared = fixture.shared();
            let raw = fixture.dataflow(&fixture.parts(&shared));
            assert!(raw.conditional_aliases.is_empty(), "{invalid}");
        }
    }
}

#[test]
fn preformed_conditional_holder_proves_entry_then_exit_then_view_end() {
    use crate::ownership_checking::{
        UnitDropPoint as Point, UnitDropTarget as Target, UnitIterationCleanupAction as Action,
    };
    let text = "fun read(xs: List<Int>) {}
fun invoke(f: () -> Unit) { val used = f() }
fun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) {
    val one: () -> Unit = { read(xs) }
    val two: () -> Unit = { read(ys) }
    val selected = if (flag) one else two
    val used = invoke(selected)
}";
    for rooted in [false, true] {
        let fixture = Fixture::standard_source("preformed-view.ko", text, rooted);
        let shared = fixture.shared();
        assert!(shared.clone().validate().is_ok());
        let raw = fixture.dataflow(&fixture.parts(&shared));
        assert!(raw.deferred.is_empty());
        let [receipt] = raw.conditional_aliases.as_slice() else {
            panic!("expected preformed receipt: {:?}", raw.drops);
        };
        let site = &receipt.witness.site;
        let holders = site.preformed.unwrap().map(|(_, binding)| binding);
        assert_eq!(holders, [fixture.local(0, "one"), fixture.local(0, "two")]);
        assert_eq!(site.chosen, fixture.local(0, "selected"));
        let view = receipt.view_end.as_ref().unwrap();
        assert_eq!(view.call(), site.call);
        assert_eq!(view.kind(), LoanKind::Shared);
        let skipped_holders = receipt.skipped_holders.unwrap();
        assert!(
            matches!(view.target(), UnitLoanTarget::Place(p) if p.is_root() && p.root() == site.chosen)
        );
        assert_eq!(
            receipt
                .witness
                .loans
                .each_ref()
                .map(|l| fixture.sources.slice(l.origin).unwrap()),
            ["xs", "ys"]
        );
        for branch in 0..2 {
            let skipped = 1 - branch;
            let entry = Point::BranchEntry {
                control: site.split,
                branch,
            };
            let exit = Point::BranchExit {
                control: site.split,
                branch,
            };
            let taken = &site.arms[branch];
            assert_eq!(skipped_holders[branch].point(), entry);
            assert_eq!(
                skipped_holders[branch].target(),
                Target::Named(holders[skipped])
            );
            assert!(raw.drops.contains(&skipped_holders[branch]));
            let rows = raw
                .drops
                .iter()
                .filter(|r| r.point() == entry || r.point() == exit)
                .map(|r| (r.point(), r.target()))
                .collect::<Vec<_>>();
            assert_eq!(
                rows,
                [
                    (entry, Target::Named(holders[skipped])),
                    (entry, Target::Named(site.arms[skipped].source)),
                    (exit, Target::Named(taken.source)),
                ]
            );
            let [
                Action::EndCaptureLoan { closure, source },
                Action::Drop(environment),
                Action::Drop(backing),
            ] = &receipt.arms[branch]
            else {
                panic!("capture retirement order")
            };
            assert_eq!(*closure, taken.formation);
            assert_eq!(*source, UnitClosureCaptureSource::Symbol(taken.source));
            assert_eq!(*environment, receipt.flat_chosen);
            assert_eq!(environment.point(), Point::CallReturn(site.call));
            assert_eq!(backing.point(), Point::CallReturn(site.call));
            assert_eq!(backing.target(), Target::Named(taken.source));
        }
        for invalid in [
            text.replace("read(ys)", "read(xs)"),
            text.replace("val one:", "var one:"),
            text.replace("one else two", "(one) else two"),
            text.replace("one else two", "two else one"),
            text.replace("one else two", "one else one"),
            text.replace(
                "val used = invoke(selected)",
                "if (flag) { return }\nval used = invoke(selected)",
            ),
            text.replace(
                "val used = invoke(selected)",
                "val used = invoke(selected)\none()",
            ),
            text.replace(
                "val used = invoke(selected)",
                "val used = invoke(selected)\nval again = invoke(selected)",
            ),
        ] {
            let other = Fixture::standard_source("preformed-negative.ko", &invalid, rooted);
            assert!(
                other
                    .dataflow(&other.prepublication_parts())
                    .conditional_aliases
                    .is_empty(),
                "{invalid}"
            );
        }
        let escape = text
            .replace("flag: Boolean) {", "flag: Boolean): () -> Unit {")
            .replace(
                "val used = invoke(selected)",
                "val used = invoke(selected)\nreturn selected",
            );
        let escape = Fixture::standard_source("preformed-escape.ko", &escape, rooted);
        let shared = escape.shared();
        let codes = shared
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect::<Vec<_>>();
        assert_eq!(codes, ["L0137"]);
        assert!(
            escape
                .dataflow(&escape.prepublication_parts())
                .conditional_aliases
                .is_empty()
        );
    }
}
