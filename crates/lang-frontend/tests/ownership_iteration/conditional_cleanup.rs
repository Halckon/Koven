use super::*;

#[test]
fn when_first_alternative_does_not_read_a_skipped_later_alternative() {
    use lang_frontend::ownership_checking::{
        CleanupCondition, CleanupConditionId, CleanupConditions, CleanupSelection,
        ClosureCaptureSource, DropPoint, DropTarget, IterationCleanupAction as Action,
    };
    fn enabled(
        table: &CleanupConditions,
        condition: CleanupConditionId,
        values: &std::collections::BTreeMap<usize, usize>,
    ) -> bool {
        match table.get(condition).unwrap() {
            CleanupCondition::Always => true,
            CleanupCondition::Never => false,
            CleanupCondition::Choice { selector, branches } => enabled(
                table,
                branches[*values
                    .get(&selector.index())
                    .expect("only executed alternatives have selector values")],
                values,
            ),
        }
    }
    let (sources, parsed, owned) = checked(
        "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, first: Boolean, gate: Boolean) { var f: () -> Unit = { read(xs) }\nval g: () -> Unit = when { first, if (gate) { block { f = ({ read(ys) }) }\ntrue } else false -> f\nelse -> f }\nval used = g() }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let control = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            matches!(
                node.payload(),
                lang_frontend::parser::Expression::When { .. }
            )
            .then_some(id)
        })
        .unwrap();
    let call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()).unwrap() == "g()").then_some(id))
        .unwrap();
    let table = owned.cleanup_conditions();
    let copied = owned
        .cleanup_steps()
        .iter()
        .flat_map(|(_, action)| match action {
            Action::SaveOwnerSnapshot { owner, .. } => table
                .owner_snapshot(*owner)
                .unwrap()
                .copies()
                .iter()
                .map(|copy| copy.target().index())
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .collect::<std::collections::BTreeSet<_>>();
    // First match skips gate entirely; the two other paths evaluate it and select old/new f.
    for (first, gate, selected) in [(0, None, "xs"), (1, Some(0), "ys"), (1, Some(1), "xs")] {
        let mut values = table
            .selectors()
            .iter()
            .enumerate()
            .filter_map(|(index, selector)| {
                if copied.contains(&index) {
                    return None;
                }
                let choice = match selector.selection() {
                    CleanupSelection::WhenAlternative {
                        entry: 0,
                        alternative: 0,
                    } => {
                        assert_eq!(selector.control(), Some(control));
                        Some(first)
                    }
                    CleanupSelection::WhenAlternative {
                        entry: 0,
                        alternative: 1,
                    } => gate,
                    CleanupSelection::Branch => gate,
                    _ => panic!("unexpected control in fixture"),
                };
                choice.map(|choice| (index, choice))
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        for (_, action) in owned.cleanup_steps() {
            if let Action::SaveOwnerSnapshot {
                condition, owner, ..
            } = action
            {
                if condition.is_some_and(|condition| !enabled(table, condition, &values)) {
                    continue;
                }
                let writes = table
                    .owner_snapshot(*owner)
                    .unwrap()
                    .copies()
                    .iter()
                    .filter(|copy| enabled(table, copy.when(), &values))
                    .map(|copy| {
                        (
                            copy.target().index(),
                            *values
                                .get(&copy.source().index())
                                .expect("copied source was evaluated"),
                        )
                    })
                    .collect::<Vec<_>>();
                values.extend(writes);
            }
        }
        for name in ["xs", "ys"] {
            let source = owned
                .captures()
                .iter()
                .find_map(|capture| {
                    (sources.slice(capture.reference_span()).unwrap() == name)
                        .then_some(capture.source())
                })
                .unwrap();
            let ClosureCaptureSource::Symbol(symbol) = source else {
                unreachable!()
            };
            let count = owned
                .drops()
                .iter()
                .filter(|fact| {
                    fact.target() == DropTarget::Named(symbol)
                        && fact.point() == DropPoint::CallReturn(call)
                        && fact
                            .condition()
                            .is_none_or(|condition| enabled(table, condition, &values))
                })
                .count();
            assert_eq!(
                count,
                usize::from(name == selected),
                "{name}: first={first}, gate={gate:?}"
            );
        }
    }
}
