//! SPEC-1046 B04：同一轮 Phase 2 的声明、实参次序与可执行边。
mod call_graph;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use call_graph::{Guard, Kind, with_source, with_standard_source};
use lang_frontend::type_checking::{UnitCallReceiverOrigin, UnitCallTarget, UnitCallableTarget};
use lang_frontend_kernel::input::Edge;

const RECEIVER: &str =
    include_str!("../../../../crates/lang-cli/tests/receiver_borrow_return_cli.rs");
const SAFE: &str =
    include_str!("../../../../crates/lang-cli/tests/native_cli/time_and_math_props.rs");

// 原生回归里的原始 Koven 文本是唯一输入，避免离线样例与 CLI 逐渐分叉。
fn inputs<const N: usize>(file: &'static str, test: &str) -> [&'static str; N] {
    let (_, body) = file.split_once(test).unwrap();
    let body = body.split("\n#[test]").next().unwrap();
    body.split("r#\"")
        .skip(1)
        .map(|s| s.split_once("\"#").unwrap().0)
        .collect::<Vec<_>>()
        .try_into()
        .expect("CLI 输入数量变化，需复核验收清单")
}

fn receiver_source() -> &'static str {
    let [text] = inputs(
        RECEIVER,
        "fn generic_receiver_borrow_return_runs_in_single_and_project_modes()",
    );
    text
}

fn property_sources() -> [&'static str; 2] {
    inputs(
        SAFE,
        "fn safe_call_extension_properties_short_circuit_and_evaluate_receiver_once()",
    )
}

#[test]
fn generic_forwarders_reach_the_same_method() -> Result<(), String> {
    let text = receiver_source();
    with_standard_source(text, |unit| {
        let get = unit.method("Holder", "get")?;
        let UnitCallableTarget::Symbol(symbol) = get.signature().target() else {
            panic!()
        };
        let target = UnitCallTarget::Symbol(symbol);
        let alternate = unit.method("Holder", "getBlock")?;
        let UnitCallableTarget::Symbol(other) = alternate.signature().target() else {
            panic!()
        };
        assert_eq!(
            alternate.signature().callable_type(),
            get.signature().callable_type()
        );
        for name in ["forwarded", "forwardedImplicit", "forwardedBlock"] {
            let body = unit.method("Holder", name)?;
            let mut graph = body.project()?;
            body.verify(&graph)?;
            let [block] = graph.blocks.as_mut_slice() else {
                panic!()
            };
            let site = block
                .steps
                .iter_mut()
                .find(|s| matches!(s.kind, Kind::Call(_)))
                .unwrap();
            let Kind::Call(call) = &mut site.kind else {
                panic!()
            };
            assert_eq!(call.target, target);
            assert_eq!(call.target_span, Some(get.signature().name_span()));
            let origin = call.receiver.unwrap().origin();
            let spelling = &text[site.span.start()..site.span.end()];
            match origin {
                UnitCallReceiverOrigin::Expression(id) => {
                    assert_eq!(name, "forwarded");
                    assert_eq!(spelling, "this.get()");
                    assert_eq!(id.source_unit(), body.facts().unit);
                    let receiver = body.facts().expression(id.expression())?.span();
                    assert_eq!(&text[receiver.start()..receiver.end()], "this");
                }
                UnitCallReceiverOrigin::ImplicitThis(owner) => {
                    assert_ne!(name, "forwarded");
                    assert_eq!(spelling, "get()");
                    assert_eq!(owner, get.declaration().id());
                }
            }
            call.target = UnitCallTarget::Symbol(other);
            call.target_span = Some(alternate.signature().name_span());
            assert!(body.verify(&graph).is_err(), "同签名替换应被拒绝");
        }
        Ok(())
    })
}

#[test]
fn safe_property_binds_a_real_getter_and_the_null_edge_skips_it() -> Result<(), String> {
    let [sign, abs] = property_sources();
    for (text, names) in [
        (
            sign,
            &["readIntSign", "readDoubleSign", "readNonNullSign"][..],
        ),
        (abs, &["readDoubleAbs"][..]),
    ] {
        with_standard_source(text, |unit| {
            for &name in names {
                let body = unit.function(name)?;
                let mut graph = body.project()?;
                body.verify(&graph)?;
                let entry = &graph.blocks[graph.entry];
                if name == "readNonNullSign" {
                    assert!(matches!(entry.edge, Edge::Return));
                    assert!(matches!(entry.steps.last().unwrap().kind, Kind::Call(_)));
                    continue;
                }
                let Edge::Branch(yes, no) = entry.edge else {
                    panic!("可空属性须短路")
                };
                let [receiver] = entry.steps.as_slice() else {
                    panic!("接收者须只求值一次")
                };
                assert_eq!(entry.guard, Some(Guard::NonNull(receiver.id)));
                let [getter] = graph.blocks[yes].steps.as_slice() else {
                    panic!()
                };
                let Kind::Call(call) = &getter.kind else {
                    panic!()
                };
                let UnitCallTarget::Declaration(id) = call.target else {
                    panic!()
                };
                let signature = body
                    .facts()
                    .typed
                    .signatures()
                    .declaration(id)
                    .unwrap()
                    .callable()
                    .unwrap();
                assert_eq!(call.target_span, Some(signature.name_span()));
                let binding = signature.trusted_extension().unwrap();
                assert!(binding.is_property());
                assert_eq!(binding.receiver_type(), call.receiver.unwrap().ty());
                let property = if name == "readDoubleAbs" {
                    "absoluteValue"
                } else {
                    "sign"
                };
                assert_eq!(signature.name(), property);
                assert_eq!(
                    &text[getter.span.start()..getter.span.end()],
                    format!("x?.{property}")
                );
                assert!(matches!(graph.blocks[no].steps[0].kind, Kind::Null));
                let mut misanchored = graph.clone();
                let Kind::Call(call) = &mut misanchored.blocks[yes].steps[0].kind else {
                    panic!()
                };
                call.target_span = Some(getter.span);
                assert!(
                    body.verify(&misanchored).is_err(),
                    "getter 声明错用用户调用区间"
                );
                graph.blocks[graph.entry].edge = Edge::Goto(yes);
                assert!(body.verify(&graph).is_err(), "丢失 null 边");
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn a_same_text_graph_from_another_analysis_is_not_a_witness() -> Result<(), String> {
    let text = "fun f(x: Int): Int = x\n";
    with_source(text, |first| {
        let graph = first.function("f")?.project()?;
        with_source(text, |second| {
            assert!(second.function("f")?.verify(&graph).is_err());
            Ok(())
        })
    })
}

#[test]
fn side_effecting_receivers_are_evaluated_once_on_both_paths() -> Result<(), String> {
    let [text, _] = property_sources();
    with_standard_source(text, |unit| {
        let body = unit.function("main")?;
        let graph = body.project()?;
        body.verify(&graph)?;
        let mut seen = vec![];
        for (index, block) in graph.blocks.iter().enumerate() {
            let Some(Guard::NonNull(receiver)) = block.guard else {
                continue;
            };
            let site = block.steps.last().unwrap();
            if !matches!(site.kind, Kind::Call(_)) {
                continue;
            }
            assert_eq!(site.id, receiver);
            seen.push(&text[site.span.start()..site.span.end()]);
            let Edge::Branch(yes, no) = block.edge else {
                panic!()
            };
            assert!(matches!(graph.blocks[yes].steps[0].kind, Kind::Call(_)));
            assert!(matches!(graph.blocks[no].steps[0].kind, Kind::Null));
            for fault in [
                "repeat",
                "missing",
                "wrong-arm",
                "duplicate-on-null",
                "drop-edge",
                "same-arm",
                "wrong-receiver",
                "wrong-guard",
            ] {
                let mut bad = graph.clone();
                match fault {
                    "repeat" => bad.blocks[index].steps.push(site.clone()),
                    "missing" => {
                        bad.blocks[index].steps.pop();
                    }
                    "same-arm" => bad.blocks[index].edge = Edge::Branch(yes, yes),
                    "wrong-receiver" => {
                        let Kind::Call(call) = &mut bad.blocks[yes].steps[0].kind else {
                            panic!()
                        };
                        call.receiver = None;
                    }
                    "wrong-guard" => bad.blocks[index].guard = Some(Guard::Truth(receiver)),
                    "wrong-arm" => bad.blocks[index].edge = Edge::Branch(no, yes),
                    "duplicate-on-null" => {
                        bad.blocks[no].steps[0] = graph.blocks[yes].steps[0].clone()
                    }
                    "drop-edge" => bad.blocks[no].edge = Edge::Return,
                    _ => unreachable!(),
                }
                assert!(body.verify(&bad).is_err(), "{fault}");
            }
        }
        assert_eq!(
            seen,
            [
                "makeInt(true)",
                "makeInt(false)",
                "makeDuration(true)",
                "makeDuration(false)"
            ]
        );
        Ok(())
    })
}

#[test]
fn named_arguments_keep_nested_calls_in_source_order() -> Result<(), String> {
    let text = "fun left(): Int = 1\nfun right(): Int = 2\nfun pair(a: Int, b: Int): Int = a\n\
                fun run(): Int = pair(b = right(), a = left())\n";
    for prefix in ["", "// 字节偏移\n"] {
        let text = format!("{prefix}{text}");
        with_source(&text, |unit| {
            let body = unit.function("run")?;
            let graph = body.project()?;
            body.verify(&graph)?;
            let steps = &graph.blocks[graph.entry].steps;
            let expressions = steps
                .iter()
                .map(|step| &text[step.span.start()..step.span.end()])
                .collect::<Vec<_>>();
            assert_eq!(
                expressions,
                ["right()", "left()", "pair(b = right(), a = left())"]
            );
            let Kind::Call(pair) = &steps[2].kind else {
                panic!()
            };
            assert_eq!(
                pair.arguments
                    .iter()
                    .map(|arg| arg.selected.parameter_index())
                    .collect::<Vec<_>>(),
                [1, 0]
            );
            for fault in [
                "order",
                "mapping",
                "span",
                "target",
                "operand",
                "selected",
                "step-span",
                "type-argument",
            ] {
                let mut bad = graph.clone();
                let steps = &mut bad.blocks[bad.entry].steps;
                let first = steps[0].clone();
                let Kind::Call(call) = &mut steps[2].kind else {
                    panic!()
                };
                match fault {
                    "order" => steps.swap(0, 1),
                    "mapping" => call.arguments.swap(0, 1),
                    "span" => call.arguments[1].span = first.span,
                    "target" => {
                        let Kind::Call(call) = first.kind else {
                            panic!()
                        };
                        let Kind::Call(second) = &mut steps[1].kind else {
                            panic!()
                        };
                        second.target = call.target;
                    }
                    "operand" => call.arguments[0].id = call.arguments[1].id,
                    "selected" => call.arguments[0].selected = call.arguments[1].selected,
                    "step-span" => steps[1].span = first.span,
                    "type-argument" => call
                        .type_arguments
                        .push(call.arguments[0].selected.parameter_type()),
                    _ => unreachable!(),
                }
                assert!(body.verify(&bad).is_err(), "{fault}");
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn whole_value_pairs_keep_the_branch_and_backedge_before_either_verdict() -> Result<(), String> {
    use lang_frontend::ownership_checking::kernel_projection::project_function;
    use lang_frontend_kernel::Failure;
    for (text, expected, branching) in [
        (
            include_str!("../../differential_cases/move-to-local.ko"),
            false,
            false,
        ),
        (
            include_str!("../../differential_cases/use-after-move.ko"),
            true,
            false,
        ),
        (
            include_str!("../../differential_cases/move-other-owner-before-join.ko"),
            false,
            true,
        ),
        (
            include_str!("../../differential_cases/use-after-conditional-move.ko"),
            true,
            true,
        ),
        (
            include_str!("../../differential_cases/fresh-owner-on-loop-backedge.ko"),
            false,
            true,
        ),
        (
            include_str!("../../differential_cases/use-after-loop-backedge.ko"),
            true,
            true,
        ),
    ] {
        with_source(text, |unit| {
            let body = unit.function("transfer")?;
            let f = body.facts();
            assert!(f.typed.is_same_analysis(unit.validated.types()));
            assert!(f.typed.is_compatible_with(
                unit.snapshot.sources(),
                &unit.snapshot.inputs(),
                unit.snapshot.validated_names().unwrap(),
                unit.environment,
            ));
            let graph = body.project()?;
            body.verify(&graph)?;
            assert_eq!(
                graph
                    .blocks
                    .iter()
                    .any(|b| matches!(b.edge, Edge::Branch(..))),
                branching
            );
            for (i, block) in graph.blocks.iter().enumerate() {
                let mut bad = graph.clone();
                bad.blocks[i].edge = match block.edge {
                    Edge::Return => Edge::Goto(graph.entry),
                    Edge::Goto(_) => Edge::Return,
                    Edge::Branch(yes, _) => Edge::Goto(yes),
                };
                assert!(body.verify(&bad).is_err(), "删除或改变边 {i}");
            }

            // B04 图先独立检查，再让既有通用投影在同一份 Phase 2 上给出所有权判定。
            let projection = project_function(text, f.ast, f.names, f.typed, body.declaration())?;
            assert!(projection.tracked > 0);
            let rejected = match projection.check() {
                Ok(()) => false,
                Err(Failure::Reject {
                    code: "MOVE_UNAVAILABLE",
                    span,
                    ..
                }) => {
                    assert_eq!(&text[span.start..span.end], "original");
                    true
                }
                Err(other) => return Err(format!("unexpected kernel failure: {other:?}")),
            };
            assert_eq!(rejected, expected);
            let observed = unit.observe()?;
            if expected {
                let [error] = observed.diagnostics() else {
                    return Err("expected one frontend rejection".into());
                };
                assert_eq!(error.code().to_string(), "L0131");
            } else {
                observed
                    .validate()
                    .map_err(|_| "expected complete ownership facts")?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn early_exit_never_rejoins_the_loop_body() -> Result<(), String> {
    let text = "fun use(i: Int) {}\nfun run(flag: Boolean) { while (flag) { if (flag) { use(1); return }; use(2) }; use(3) }\n";
    with_source(text, |unit| {
        let body = unit.function("run")?;
        let mut graph = body.project()?;
        body.verify(&graph)?;
        let mut early = graph
            .blocks
            .iter_mut()
            .filter(|b| matches!(b.edge, Edge::Return));
        let ret = early.next().unwrap();
        assert_eq!(early.count(), 1);
        ret.edge = Edge::Goto(graph.entry);
        assert!(body.verify(&graph).is_err());
        Ok(())
    })
}

#[test]
fn a_constant_capability_never_opens_the_basic_graph_gate() {
    let rejected = with_source("const val N = 3\nfun f(): Int = N\n", |_| Ok(()));
    assert_eq!(
        rejected.unwrap_err(),
        "B04: unsupported non-basic Phase 2 unit"
    );
}

#[test]
fn the_three_cli_inputs_cover_each_user_function_and_method() -> Result<(), String> {
    use lang_frontend::name_resolution::SymbolKind;
    let fixtures = std::iter::once(receiver_source()).chain(property_sources());
    let mut counts = vec![];
    for text in fixtures {
        counts.push(with_standard_source(text, |unit| {
            let f = unit.function("main")?.facts();
            let mut functions = 0;
            let mut methods = 0;
            for d in f
                .names
                .index()
                .declarations()
                .iter()
                .filter(|d| d.source_unit() == f.unit)
            {
                if d.kind() == SymbolKind::Function {
                    let body = unit.function(d.name())?;
                    body.verify(&body.project()?)?;
                    functions += 1;
                } else if let Some(class) = f
                    .typed
                    .signatures()
                    .declaration(d.id())
                    .and_then(|s| s.nominal())
                {
                    for member in class.members() {
                        let body = unit.method(d.name(), member.name())?;
                        assert_eq!(body.signature().target(), member.target());
                        body.verify(&body.project()?)?;
                        methods += 1;
                    }
                }
            }
            Ok((functions, methods))
        })?);
    }
    assert_eq!(counts, [(4, 12), (6, 0), (2, 0)]);
    Ok(())
}

#[test]
fn unsupported_sources_and_damaged_graphs_fail_at_different_stages() -> Result<(), String> {
    let text =
        "fun unsupported() { loop { break } }\nfun f(x: Int): Int = x\nfun g(x: Int): Int = x\n";
    with_source(text, |unit| {
        let unhandled = unit.function("unsupported")?;
        assert_eq!(
            unhandled.project().err().as_deref(),
            Some("B04: unsupported statement")
        );
        let body = unit.function("f")?;
        let graph = body.project()?;
        body.verify(&graph)?;
        for fault in [
            "extra-block",
            "entry",
            "wrong-declaration",
            "body-span",
            "self-loop",
        ] {
            let mut bad = graph.clone();
            match fault {
                "extra-block" => bad.blocks.push(graph.blocks[0].clone()),
                "entry" => bad.entry = usize::MAX,
                "wrong-declaration" => bad.caller = unit.function("g")?.signature().target(),
                "body-span" => bad.span = body.signature().name_span(),
                "self-loop" => bad.blocks[0].edge = Edge::Goto(bad.entry),
                _ => unreachable!(),
            }
            assert!(body.verify(&bad).is_err(), "{fault}");
        }
        Ok(())
    })
}

#[test]
fn unsupported_control_or_calls_cannot_pass_as_a_flat_list_of_evaluations() -> Result<(), String> {
    let text = "fun eager(a: Boolean, b: Boolean): Boolean = a == b\n\
                fun lazy(a: Boolean, b: Boolean): Boolean = a && b\n\
                fun closure() { val f = { 1 } }\n\
                fun fatal() { error(\"stop\") }\n\
                fun stop(): Nothing = error(\"stop\")\n\
                fun forwarded(): Nothing = stop()\n\
                fun branch(flag: Boolean): Int = if (flag) stop() else 1\n\
                fun read(first: String, own n: Int, last: String): Unit {}\n\
                fun suffix() { read(\"prefix\", stop(), \"unreachable\") }\n\
                enum class Msg { Text(text: String), Quit }\n\
                fun qualified(): Msg = Msg.Text(\"x\")\n\
                fun indirect(f: (Int) -> Int): Int = f(1)\n";
    with_source(text, |unit| {
        // 将一个真实直线候选改挂到同轮的其他声明并填入实际表达式。只比 ID 与区间
        // 会放过把短路条件或延迟执行的 lambda 体当成普通顺序求值的错误。
        let seed = unit.function("eager")?.project()?;
        for name in [
            "lazy",
            "closure",
            "fatal",
            "forwarded",
            "branch",
            "suffix",
            "qualified",
            "indirect",
        ] {
            let body = unit.function(name)?;
            assert!(body.project().is_err(), "{name}");
            let mut flat = seed.clone();
            flat.caller = body.signature().target();
            flat.span = body.span();
            let f = body.facts();
            flat.blocks[0].steps = f
                .ast
                .expressions()
                .iter()
                .filter(|(_, node)| {
                    body.span().start() <= node.span().start()
                        && node.span().end() <= body.span().end()
                })
                .map(|(id, node)| call_graph::Step {
                    id: f.id(id),
                    span: node.span(),
                    kind: Kind::Eval,
                })
                .collect();
            let reason = body.verify(&flat).expect_err(name);
            assert!(reason.contains("unsupported"), "{name}: {reason}");
        }
        Ok(())
    })
}
