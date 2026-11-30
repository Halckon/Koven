#[test]
fn named_range_terminal_independent_owner_requires_actual_edges_and_distinct_cut() {
    use crate::ssa::unit_lower_test_support::parsed;
    use lang_frontend::{
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
        },
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitLoanTarget, UnitPreflightFacts,
            UnitValueDeliveryKind, check_compilation_unit_ownership,
        },
        source::SourceMap,
        type_checking::{check_compilation_unit_types, standard_environments},
    };
    let original = super::NAMED_TERMINAL_OTHER;
    let inputs = [
        (true, false, original.to_owned()),
        (
            false,
            false,
            original.replace("            consume(backing)\n", ""),
        ),
        (
            false,
            true,
            original.replace("consume(other); return", "consume(backing); return"),
        ),
        (
            false,
            true,
            original.replace("consume(other); return", "consume(other); mark(1); return"),
        ),
    ];
    for (selected, rejects, source) in inputs {
        for reverse in [false, true] {
            let mut sources = SourceMap::new();
            let (provider_id, provider) = parsed(
                &mut sources,
                "ranges.ko",
                include_str!("../../../../lang-std/koven/algorithms/ranges.ko"),
            );
            let (app_id, app) = parsed(&mut sources, "main.ko", &source);
            let mut inputs = [
                SourceUnitInput::new("std", "koven/algorithms/ranges.ko", provider_id, &provider),
                SourceUnitInput::new("app", "app/main.ko", app_id, &app),
            ];
            if reverse {
                inputs.reverse();
            }
            let (name_env, mut types) = standard_environments();
            types.authorize_range_source(&sources, provider_id).unwrap();
            types
                .authorize_range_extension_source(&sources, provider_id)
                .unwrap();
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
                .unwrap()
                .validate()
                .unwrap();
            let app_unit = names
                .names()
                .index()
                .source_units()
                .iter()
                .find(|source| source.source_id() == app_id)
                .unwrap()
                .id();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                .unwrap()
                .validate()
                .unwrap();
            let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                .unwrap();
            let diagnostics: Vec<_> = owned
                .diagnostics()
                .iter()
                .map(|d| {
                    (
                        d.code().to_string(),
                        sources.slice(d.primary_span()).unwrap(),
                    )
                })
                .collect();
            let move_row: Vec<_> = owned
                .value_deliveries()
                .iter()
                .filter(|row| {
                    row.kind() == UnitValueDeliveryKind::Move
                        && row.call().source_unit() == app_unit
                        && sources.slice(
                            app.ast()
                                .expressions()
                                .get(row.call().expression())
                                .unwrap()
                                .span(),
                        ) == Ok("consume(other)")
                })
                .collect();
            let authorities = owned.closed_range_join_authorities();
            if rejects {
                assert!(authorities.is_empty());
                assert!(
                    diagnostics
                        .iter()
                        .any(|(code, source)| code == "L0135" && *source == "backing"),
                    "{diagnostics:?}"
                );
                assert!(owned.validate().is_err());
                continue;
            }
            assert!(
                diagnostics.is_empty(),
                "exact source diagnostics: {diagnostics:?}"
            );
            let [other_move] = move_row.as_slice() else {
                panic!(
                    "exact independent Move, reverse={reverse}: {diagnostics:?} moves={move_row:?}"
                );
            };
            assert_eq!(other_move.argument().source_unit(), app_unit);
            assert_eq!(
                sources.slice(
                    app.ast()
                        .expressions()
                        .get(other_move.call().expression())
                        .unwrap()
                        .span()
                ),
                Ok("consume(other)")
            );
            let other = other_move.place().filter(|p| p.is_root()).unwrap().root();
            assert_eq!(other.source_unit(), app_unit);
            let binding = owned
                .borrow_results()
                .bindings()
                .iter()
                .find(|row| row.binding().source_unit() == app_unit)
                .unwrap();
            let UnitLoanTarget::Place(backing) = binding.origin() else {
                panic!("exact backing root")
            };
            assert!(backing.is_root());
            assert_ne!(backing.root(), other);
            let points = |root| {
                owned
                    .drops()
                    .iter()
                    .filter_map(|row| {
                        (row.target() == UnitDropTarget::Named(root)).then_some(row.point())
                    })
                    .collect::<Vec<_>>()
            };
            let ends: Vec<_> = owned
                .borrow_results()
                .ends()
                .iter()
                .filter_map(|row| (row.binding() == binding.binding()).then_some(row.point()))
                .collect();
            let other_points = points(other);
            let [UnitDropPoint::BranchExit { control, branch: 1 }] = other_points.as_slice() else {
                panic!("one actual opposite drop for the distinct owner");
            };
            let early = |point: &UnitDropPoint| {
                matches!(point, UnitDropPoint::ControlTransfer(id)
            if id.source_unit() == app_unit
            && sources.slice(app.ast().expressions().get(id.expression()).unwrap().span()) == Ok("return"))
            };
            assert_eq!(ends.len(), 2, "{ends:?}");
            let [terminal] = ends
                .iter()
                .filter(|point| early(point))
                .copied()
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual early Range End: {ends:?}");
            };
            if selected {
                let authority = authorities
                    .get(&binding.binding())
                    .expect("actual terminal-and-normal receipt");
                assert_eq!(authority.control(), *control);
                let UnitDropPoint::ControlTransfer(jump) = terminal else {
                    unreachable!()
                };
                assert_eq!(authority.terminal(), Some(jump));
                assert_eq!(authority.terminal_move(), Some(other_move.call()));
                assert_eq!(points(backing.root()), [terminal]);
                let [backing_move] = owned
                    .value_deliveries()
                    .iter()
                    .filter(|row| {
                        row.kind() == UnitValueDeliveryKind::Move
                            && row.place().is_some_and(|place| {
                                place.is_root() && place.root() == backing.root()
                            })
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one real normal backing Move");
                };
                assert_eq!(backing_move.call().source_unit(), app_unit);
                assert_eq!(
                    sources.slice(
                        app.ast()
                            .expressions()
                            .get(backing_move.call().expression())
                            .unwrap()
                            .span()
                    ),
                    Ok("consume(backing)")
                );
                assert!(ends.iter().any(|point| matches!(*point, UnitDropPoint::AfterStatement(id)
                if matches!(app.ast().statements().get(id.statement()).unwrap().payload(),
                    lang_frontend::parser::Statement::Expression { expression }
                        if sources.slice(app.ast().expressions().get(*expression).unwrap().span()) == Ok("observe(part)")))));
            } else {
                assert!(authorities.is_empty());
                assert!(points(backing.root()).contains(&terminal));
            }
            assert!(owned.validate().is_ok(), "actual Unit owner rows are valid");
        }
    }
}
