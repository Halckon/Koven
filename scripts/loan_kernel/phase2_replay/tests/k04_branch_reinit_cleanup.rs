//! SPEC-1412 K04：两臂分别覆盖或先交付后重建同一槽。前端仅对照静态动作，
//! 各返回路径的具体实例及其顺序由离线重放核验。
#[allow(dead_code, unused_imports)]
mod call_cleanup;
#[allow(dead_code)]
mod call_graph;
#[allow(dead_code, unused_imports)]
mod cleanup_input;
#[path = "../../rust/tests/support/flow_paths.rs"]
mod flow_paths;
#[allow(dead_code)]
#[path = "call_graph/guarded.rs"]
mod guarded;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use call_cleanup::{Comparison, project};
use call_graph::with_source;
use lang_frontend_kernel::{
    Failure,
    cleanup::{
        self, Action, ResourceId,
        trace::{
            Disposition::{self, Overwrite, Own, Return},
            Event, Instance, Replay,
        },
    },
    graph, ownership,
};

const SOURCE: &str = r#"
class Resource(val name: String) { deinit() { println(this.name) } }
fun consume(own item: Resource): Unit { println("consume") }
fun replace(flag: Boolean): Unit {
    var current = Resource("old")
    val sibling = Resource("sibling")
    if (flag) {
        current = Resource("overwritten")
    } else {
        consume(current)
        current = Resource("reinitialized")
    }
    println("join")
}
"#;

const OVERWRITE: &str = r#"current = Resource("overwritten")"#;
const REINIT: &str = r#"current = Resource("reinitialized")"#;

const fn site(block: usize, init_index: usize) -> ResourceId {
    ResourceId { block, init_index }
}

const OLD: ResourceId = site(0, 0);
const SIBLING: ResourceId = site(0, 1);
const OVERWRITTEN: ResourceId = site(1, 0);
const REINITIALIZED: ResourceId = site(2, 1);

fn event(
    step: usize,
    statement: usize,
    owner: usize,
    site: ResourceId,
    disposition: Disposition,
) -> Event {
    Event {
        step,
        statement,
        owner,
        instance: Instance {
            site,
            occurrence: 1,
        },
        disposition,
    }
}

fn reject(replay: &Replay<'_>, path: &[usize], bad: &[Event]) {
    assert_eq!(
        replay.verify(path, bad),
        Err(Failure::Invalid(
            "resource trace does not match the selected path"
        ))
    );
}

#[test]
fn each_arm_drops_only_its_own_replacement_at_exit() -> Result<(), String> {
    for early in [None, Some(OVERWRITE), Some(REINIT)] {
        let source = match early {
            Some(stmt) => SOURCE.replace(stmt, &format!("{stmt}\n        return")),
            None => SOURCE.to_owned(),
        };
        with_source(&source, |unit| {
            let r = project(unit, "replace")?;
            assert_eq!(r.compare(&unit.observe()?)?, Comparison::Match);
            assert_eq!(r.moves().count(), 1);
            assert_eq!(r.drops.len(), if early.is_some() { 5 } else { 3 });
            assert_eq!(r.traces.len(), 2);

            let checked = ownership::analyze(graph::validate(r.input).unwrap()).unwrap();
            let input = checked.graph().input();
            let flags = cleanup::flow_flags(input).unwrap();
            flow_paths::verify_bounded_returns(input, &flags, &r.traces).unwrap();
            let replay = Replay::new(input).unwrap();
            let plan = cleanup::plan(&checked).unwrap();
            cleanup::verify(&checked, &plan).unwrap();

            for (assignment, disposition, new, other) in [
                (OVERWRITE, Overwrite, OVERWRITTEN, REINITIALIZED),
                (REINIT, Own { argument: 0 }, REINITIALIZED, OVERWRITTEN),
            ] {
                // 两臂动态实例不同，即使它们在同一出口属于同一变量和同一静态类型。
                let span = input.blocks[new.block].statements[new.init_index].span;
                assert_eq!(&source[span.start..span.end], assignment);
                let (path, step, end) = if early == Some(assignment) {
                    (vec![0, new.block], 1, new.init_index + 1)
                } else {
                    (vec![0, new.block, 3], 2, 0)
                };
                let events = &r.traces[&path];
                assert_eq!(
                    events.as_slice(),
                    [
                        event(1, 0, 0, OLD, disposition),
                        event(step, end, 1, SIBLING, Return),
                        event(step, end, 0, new, Return),
                    ]
                );
                assert_eq!(
                    cleanup::plan_path(&checked, &path).unwrap(),
                    [
                        Action {
                            owner: 1,
                            resource: SIBLING
                        },
                        Action {
                            owner: 0,
                            resource: new
                        },
                    ]
                );

                // 先核验完整路径，再分别漏掉或重复旧值处置和新值清理。
                for i in [0, 2] {
                    let mut missing = events.clone();
                    missing.remove(i);
                    reject(&replay, &path, &missing);
                    let mut duplicate = events.clone();
                    duplicate.insert(i, events[i]);
                    reject(&replay, &path, &duplicate);
                }
                let mut swapped = events.clone();
                swapped[1].instance = events[2].instance;
                swapped[2].instance = events[1].instance;
                reject(&replay, &path, &swapped);

                let mut reordered = events.clone();
                reordered.swap(1, 2);
                reject(&replay, &path, &reordered);

                // 即使汇合时静态来源集合包含二者，也不能换成另一臂的同型实例。
                let mut wrong = plan.clone();
                wrong.get_mut(&path).unwrap()[1].resource = other;
                assert_eq!(
                    cleanup::verify(&checked, &wrong),
                    Err(Failure::Invalid("incorrect resource or owner at return"))
                );
                let mut reversed = plan.clone();
                reversed.get_mut(&path).unwrap().reverse();
                assert_eq!(
                    cleanup::verify(&checked, &reversed),
                    Err(Failure::Invalid(
                        "cleanup must follow reverse declaration order"
                    ))
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn after_join_only_the_replacement_is_delivered() -> Result<(), String> {
    let source = SOURCE.replace(r#"println("join")"#, "consume(current)");
    with_source(&source, |unit| {
        let r = project(unit, "replace")?;
        assert_eq!(r.compare(&unit.observe()?)?, Comparison::Match);
        assert_eq!(r.moves().count(), 2);
        assert_eq!(r.drops.len(), 2);
        let flags = cleanup::flow_flags(&r.input).unwrap();
        flow_paths::verify_bounded_returns(&r.input, &flags, &r.traces).unwrap();
        let replay = Replay::new(&r.input).unwrap();
        for (first, new) in [
            (Overwrite, OVERWRITTEN),
            (Own { argument: 0 }, REINITIALIZED),
        ] {
            let path = [0, new.block, 3];
            let events = &r.traces[&path[..]];
            assert_eq!(
                events.as_slice(),
                [
                    event(1, 0, 0, OLD, first),
                    event(2, 0, 0, new, Own { argument: 0 }),
                    event(2, 1, 1, SIBLING, Return),
                ]
            );
            // 仅交换同一变量的新旧实例，保留两次处置的类型、位置、根和动作。
            let mut swapped = events.clone();
            swapped[0].instance = events[1].instance;
            swapped[1].instance = events[0].instance;
            reject(&replay, &path, &swapped);
        }
        Ok(())
    })
}

#[test]
fn moving_without_reinitialization_leaves_drops_unpublished() -> Result<(), String> {
    with_source(&SOURCE.replace(REINIT, ""), |unit| {
        let r = project(unit, "replace")?;
        assert_eq!(
            r.compare(&unit.observe()?)?,
            Comparison::Deferred {
                deliveries: 1,
                drops: 0,
                conditional: 1,
                unpublished: 2,
            }
        );
        let flags = cleanup::flow_flags(&r.input).unwrap();
        flow_paths::verify_bounded_returns(&r.input, &flags, &r.traces).unwrap();
        // 这里只校验离线模型。缺少再赋值后，移出臂的唯一出口动作是析构 sibling。
        assert_eq!(
            r.traces[&[0, 1, 3][..]],
            [
                event(1, 0, 0, OLD, Overwrite),
                event(2, 0, 1, SIBLING, Return),
                event(2, 0, 0, OVERWRITTEN, Return),
            ]
        );
        assert_eq!(
            r.traces[&[0, 2, 3][..]],
            [
                event(1, 0, 0, OLD, Own { argument: 0 }),
                event(2, 0, 1, SIBLING, Return),
            ]
        );
        Ok(())
    })
}
