//! P1 / M2-B04 契约测试：布尔短路、循环守卫回边、提前返回与索引辅助实参构图校验。
//!
//! 严格位于 ADR-0048 离线只读边界内：仅验证同一轮 Phase 2 的 `call_graph` 投影与独立校验，
//! 不触碰任何生产诊断或代码生成路径。

#[allow(dead_code)]
mod call_graph;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use call_graph::{Guard, Kind, with_source};
use lang_frontend_kernel::input::Edge;

#[test]
fn b04_short_circuit_and_or_preserve_bypass_and_reject_flattening() -> Result<(), String> {
    for op in ["&&", "||"] {
        let source = format!(
            r#"
fun lhs(): Boolean = true
fun rhs(): Boolean = false
fun sink(first: Boolean, second: Boolean, third: Boolean): Unit {{}}
fun run(): Unit {{ sink(third = rhs(), second = lhs() {op} rhs(), first = lhs()) }}
"#
        );
        with_source(&source, |unit| {
            let body = unit.function("run")?;
            let graph = body.project()?;
            body.verify(&graph)?;

            let entry = &graph.blocks[graph.entry];
            let [before, left] = entry.steps.as_slice() else {
                panic!("entry must evaluate only first arg and lhs");
            };
            assert_eq!(entry.guard, Some(Guard::Truth(left.id)));
            let Edge::Branch(yes, no) = entry.edge else {
                panic!("short-circuit requires binary branch");
            };
            let (rhs_block, skip_block) = if op == "&&" { (yes, no) } else { (no, yes) };
            let [right] = graph.blocks[rhs_block].steps.as_slice() else {
                panic!("rhs must evaluate exactly once");
            };
            assert!(graph.blocks[skip_block].steps.is_empty());
            let Edge::Goto(join) = graph.blocks[skip_block].edge else {
                panic!("skip branch must goto join");
            };
            assert!(matches!(graph.blocks[rhs_block].edge, Edge::Goto(next) if next == join));

            // 故障注入：互换分支、丢弃旁路、提前求值 rhs、重复 rhs、扁平化抹除条件边均须失败。
            for fault in ["wrong-arm", "lost-bypass", "early", "repeated", "flat"] {
                let mut bad = graph.clone();
                match fault {
                    "wrong-arm" => bad.blocks[bad.entry].edge = Edge::Branch(no, yes),
                    "lost-bypass" => bad.blocks[bad.entry].edge = Edge::Goto(rhs_block),
                    "early" => {
                        bad.blocks[rhs_block].steps.clear();
                        bad.blocks[bad.entry].steps.push(right.clone());
                    }
                    "repeated" => bad.blocks[rhs_block].steps.push(right.clone()),
                    "flat" => {
                        let mut flat = entry.clone();
                        flat.steps.push(right.clone());
                        flat.steps.extend_from_slice(&graph.blocks[join].steps);
                        flat.guard = None;
                        flat.edge = Edge::Return;
                        bad.blocks = vec![flat];
                        bad.entry = 0;
                    }
                    _ => unreachable!(),
                }
                assert!(
                    body.verify(&bad).is_err(),
                    "fault `{fault}` for `{op}` must fail B04 verification (before={:?})",
                    before.id
                );
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn b04_loop_guard_backedge_and_early_return_cannot_bypass_header() -> Result<(), String> {
    let source = r#"
fun check(): Boolean = false
fun mark(step: Int): Unit {}
fun run(flag: Boolean): Unit {
    while (check() || flag && check()) {
        if (flag) {
            mark(1)
            return
        }
        mark(2)
    }
    mark(3)
}
"#;
    with_source(source, |unit| {
        let body = unit.function("run")?;
        let graph = body.project()?;
        body.verify(&graph)?;

        let Edge::Goto(header) = graph.blocks[graph.entry].edge else {
            panic!("entry must jump to loop header");
        };
        let Edge::Branch(_, rhs) = graph.blocks[header].edge else {
            panic!("loop header must branch on `||`");
        };

        // 故障 1：回边跳过 header 直接进入 rhs 必须被拒绝。
        let mut bad_backedge = graph.clone();
        let back_block = bad_backedge
            .blocks
            .iter_mut()
            .enumerate()
            .find(|(id, b)| *id != graph.entry && matches!(b.edge, Edge::Goto(t) if t == header))
            .expect("loop backedge block")
            .1;
        back_block.edge = Edge::Goto(rhs);
        assert!(body.verify(&bad_backedge).is_err());

        // 故障 2：提前 return 块改跳回 entry 必须被拒绝。
        let mut bad_return = graph;
        let ret_block = bad_return
            .blocks
            .iter_mut()
            .find(|b| matches!(b.edge, Edge::Return))
            .expect("return block");
        ret_block.edge = Edge::Goto(bad_return.entry);
        assert!(body.verify(&bad_return).is_err());
        Ok(())
    })
}

#[test]
fn b04_indexed_auxiliary_arguments_preserve_evaluation_and_element_place() -> Result<(), String> {
    let template = r#"
class Item(val label: String)
fun pick(left: Item, source: Item, right: Item): borrow String from source = source.label
fun f(a: Item, xs: CONTAINER<Item>, ys: CONTAINER<Item>, i: Int, j: Int): borrow String from a =
    pick(right = ys[j], source = a, left = xs[i])
"#;
    for container in ["List", "MutableList", "Array"] {
        let source = template.replace("CONTAINER", container);
        with_source(&source, |unit| {
            let body = unit.function("f")?;
            let graph = body.project()?;
            body.verify(&graph)?;
            let steps = &graph.blocks[graph.entry].steps;
            let spellings: Vec<&str> = steps
                .iter()
                .map(|s| &source[s.span.start()..s.span.end()])
                .collect();
            assert_eq!(
                spellings,
                [
                    "ys",
                    "j",
                    "ys[j]",
                    "a",
                    "xs",
                    "i",
                    "xs[i]",
                    "pick(right = ys[j], source = a, left = xs[i])",
                ]
            );
            let Kind::Call(call) = &steps[7].kind else {
                panic!("last step must be pick call");
            };
            assert_eq!(
                call.arguments
                    .iter()
                    .map(|a| a.selected.parameter_index())
                    .collect::<Vec<_>>(),
                [2, 1, 0]
            );
            assert!(call.arguments[0].element.is_some());
            assert!(call.arguments[1].element.is_none());
            assert!(call.arguments[2].element.is_some());

            // 故障注入：交换求值步骤、抹去 element_place、互换两个 element_place、给非索引实参伪造 element_place。
            let mut swapped_steps = graph.clone();
            swapped_steps.blocks[swapped_steps.entry].steps.swap(0, 4);
            assert!(body.verify(&swapped_steps).is_err());

            for fault in ["missing-place", "other-place", "extra-place"] {
                let mut bad = graph.clone();
                let Kind::Call(call) = &mut bad.blocks[bad.entry].steps[7].kind else {
                    panic!("expected call");
                };
                match fault {
                    "missing-place" => call.arguments[0].element = None,
                    "other-place" => call.arguments[0].element = call.arguments[2].element,
                    "extra-place" => call.arguments[1].element = call.arguments[2].element,
                    _ => unreachable!(),
                }
                assert!(body.verify(&bad).is_err(), "{container}: {fault}");
            }
            Ok(())
        })?;
    }
    Ok(())
}
