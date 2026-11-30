//! The real Checker visits feed an explicit candidate; ordinary L0164 is unchanged.
use super::*;
use crate::{
    ownership_checking::{UnitDropTarget, UnitIterationCleanupAction},
    type_checking::UnitItemId,
};

#[test]
fn actual_owned_checker_visits_feed_isolated_finite_cleanup() {
    use crate::ownership_checking::compilation_unit::dataflow::drop_planner::finite_selected_loop_plan::{
        Collector, Index, Role, plan_selected,
    };
    let original = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) {
    var f: () -> Unit = {}
    for (flag in flags) { f = if (flag) ({ read(xs) }) else ({ read(ys) }) }
    val used = f()
}";
    let borrowed = original.replace("own xs:", "xs:").replace("own ys:", "ys:");
    let escaped_shape = original.replace("val used = f()", "val used = f()\n    val again = f()");
    let moved = original.replace("    for (flag", "    val parked = xs\n    for (flag");
    let mut rejected = Vec::new();
    for rooted in [false, true] {
        for (text, candidate) in [
            (original, true),
            (borrowed.as_str(), false),
            (escaped_shape.as_str(), false),
            (moved.as_str(), false),
        ] {
            let fixture = Fixture::standard_source("owned-selected-loop.ko", text, rooted);
            let source = fixture.source(0);
            let actual = fixture.shared();
            let parts = fixture.prepublication_parts();
            let (declaration, root) = fixture
                .names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|decl| decl.source_unit() == source && decl.name() == "run")
                .map(|decl| (decl.id(), UnitItemId::new(source, decl.root())))
                .unwrap();
            let shape_failure = with_fixture_checker(&fixture, &parts, false, |checker| {
                let collect = Collector::begin(checker, declaration, root);
                if !candidate {
                    assert!(
                        collect.is_err(),
                        "near source must not arm; rooted={rooted}"
                    );
                    return None;
                }
                let collect = match collect {
                    Ok(collect) => collect,
                    Err(error) => return Some((rooted, format!("typed recognition: {error:?}"))),
                };
                checker.test_state.selected_owned_loop = Some(Box::new(collect));
                eprintln!("typed source recognized: rooted={rooted}");
                let ordinary = checker.run().unwrap();
                assert!(ordinary.iterations.is_empty() && ordinary.drops.is_empty());
                assert_eq!(checker.diagnostics.len(), 1);
                assert_eq!(checker.diagnostics[0].code().to_string(), "L0164");
                let collector = *checker.test_state.selected_owned_loop.take().unwrap();
                let ready = collector.finish().unwrap_or_else(|error| {
                    panic!("actual Checker cut rooted={rooted}: {error:?}")
                });
                eprintln!("genuine Checker cuts completed: rooted={rooted}");
                let (private, obstruction) = match plan_selected(checker, ready).unwrap() {
                    Ok(private) => {
                        assert!(private.verifies_role_coverage());
                        private.into_parts()
                    }
                    Err(error) => return Some((rooted, format!("ordinary Planner: {error:?}"))),
                };
                assert_eq!(checker.diagnostics[0].primary_span(), obstruction);
                assert!(matches!(
                    private.retire_first().target(),
                    UnitDropTarget::Named(_)
                ));
                assert_eq!(private.normal().len(), 2);
                for (role, count) in [
                    (Role::ZeroThin, 5),
                    (Role::CurrentX, 6),
                    (Role::CurrentY, 6),
                ] {
                    let actions = private.actions(role);
                    assert_eq!(actions.len(), count);
                    assert!(matches!(
                        actions[0].1,
                        UnitIterationCleanupAction::FinishProvider(_)
                    ));
                    assert!(matches!(
                        actions[1].1,
                        UnitIterationCleanupAction::EndSource(_)
                    ));
                }
                let provider = private.provider();
                assert!(Index::build([private.clone(), private.clone()]).is_none());
                let index = Index::build([private]).unwrap();
                assert!(index.get(checker.typed, root, provider).is_some());
                let wrong = Fixture::standard_source("same-bytes.ko", original, rooted);
                assert!(index.get(wrong.typed.types(), root, provider).is_none());
                assert_eq!(checker.diagnostics.len(), 1);
                None
            });
            rejected.extend(shape_failure);
            if candidate {
                assert!(actual.validate().is_ok());
            }
        }
    }
    assert!(
        rejected.is_empty(),
        "finite integration failures: {rejected:?}"
    );
}
