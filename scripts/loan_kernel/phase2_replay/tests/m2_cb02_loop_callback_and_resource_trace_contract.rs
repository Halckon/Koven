//! P1 / M2 CB-02 预处理多根资源轨迹、flow_flags 故障注入与短路清理契约测试。
//!
//! 严格位于 ADR-0048 离线只读回放边界内：不触及任何生产诊断或 codegen 切换，
//! 直接核对 `call_cleanup::project`、`flow_flags` 与 `flow_paths::verify_bounded_returns`
//! 在合法计划与多项定向故障注入下的确定性行为。

#[allow(dead_code)]
mod call_cleanup;
#[allow(dead_code)]
mod call_graph;
#[allow(dead_code)]
mod call_loans;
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
#[allow(dead_code)]
#[path = "call_cleanup/short_circuit.rs"]
mod short_circuit;

use call_cleanup::{CONDITIONAL, EARLY, LIVE, LOOP, REINITIALIZED, STRAIGHT};
use lang_frontend_kernel::{
    Failure,
    cleanup::{FlowFlagPlan, flow_flags},
};

#[test]
fn m2_prepared_two_roots_flow_flags_and_fault_injection() -> Result<(), String> {
    let source = include_str!(
        "../../../../crates/lang-codegen/tests/fixtures/prepared-partial-resource/two-roots.ko"
    );
    call_graph::with_source(source, |unit| {
        let cleanup = call_cleanup::project(unit, "run")?;
        let owned = unit.observe()?;
        assert_eq!(
            cleanup.compare(&owned)?,
            call_cleanup::Comparison::Deferred {
                deliveries: 1,
                drops: 1,
                conditional: 1,
                unpublished: 0,
            }
        );

        let input = &cleanup.input;
        let clean_plan = flow_flags(input).map_err(|e| format!("{e:?}"))?;
        assert_eq!(
            flow_paths::verify_bounded_returns(input, &clean_plan, &cleanup.traces),
            Ok(())
        );

        let expect_mismatch = |plan: &FlowFlagPlan, label: &str| {
            assert_eq!(
                flow_paths::verify_bounded_returns(input, plan, &cleanup.traces),
                Err(Failure::Invalid(
                    "cleanup flags differ from resource events"
                )),
                "fault injection `{label}` must be rejected"
            );
        };

        // 故障 1：删掉合流出口上的条件析构槽（只保留 always_owned）。
        let mut drop_conditional = flow_flags(input).map_err(|e| format!("{e:?}"))?;
        let drops = drop_conditional.returns.get_mut(&3).unwrap();
        assert_eq!(drops.len(), 2);
        drops.retain(|slot| slot.always_owned);
        assert_eq!(drops.len(), 1);
        expect_mismatch(&drop_conditional, "drop_conditional_return");

        // 故障 2：删掉交付臂清标志动作（只保留 owned=true 写入）。
        let mut drop_clear = flow_flags(input).map_err(|e| format!("{e:?}"))?;
        for writes in drop_clear.writes.values_mut() {
            writes.retain(|w| w.owned);
        }
        expect_mismatch(&drop_clear, "drop_flag_clear");

        // 故障 3：颠倒合流出口的逆声明序析构顺序。
        let mut reversed_exit = clean_plan;
        reversed_exit.returns.get_mut(&3).unwrap().reverse();
        expect_mismatch(&reversed_exit, "reversed_return_drops");
        Ok(())
    })
}

#[test]
fn m2_flow_flags_multi_shape_fault_injection_matrix() -> Result<(), String> {
    for (label, source, name, expected_paths) in [
        ("straight", STRAIGHT, "atJoin", 1),
        ("conditional", CONDITIONAL, "atJoin", 2),
        ("early", EARLY, "atJoin", 2),
        ("reinitialized", REINITIALIZED, "atJoin", 2),
        ("live_overwrite", LIVE, "replaceIf", 2),
        ("loop_round", LOOP, "atJoin", 3),
    ] {
        call_graph::with_source(source, |unit| {
            let reference = call_cleanup::project(unit, name)?;
            let input = &reference.input;
            assert_eq!(reference.traces.len(), expected_paths, "{label}");

            let plan = flow_flags(input).map_err(|e| format!("{e:?}"))?;
            assert_eq!(
                flow_paths::verify_bounded_returns(input, &plan, &reference.traces),
                Ok(()),
                "{label} clean plan"
            );

            let mut broken = plan;
            match label {
                "conditional" => {
                    for writes in broken.writes.values_mut() {
                        writes.retain(|w| w.owned);
                    }
                }
                "live_overwrite" => broken.overwrites.clear(),
                "loop_round" => broken.storage_ends.clear(),
                "reinitialized" => {
                    for actions in broken.returns.values_mut() {
                        actions.reverse();
                    }
                }
                _ => broken.returns.clear(),
            }
            assert_eq!(
                flow_paths::verify_bounded_returns(input, &broken, &reference.traces),
                Err(Failure::Invalid(
                    "cleanup flags differ from resource events"
                )),
                "{label} broken plan"
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn m2_short_circuit_flow_flags_and_unsupported_lowering_contract() -> Result<(), String> {
    for (text, _, _) in short_circuit::cases() {
        call_graph::with_source(&text, |unit| {
            let cleanup = call_cleanup::project(unit, "atJoin")?;
            let input = &cleanup.input;
            let plan = flow_flags(input).map_err(|e| format!("{e:?}"))?;
            assert_eq!(
                flow_paths::verify_bounded_returns(input, &plan, &cleanup.traces),
                Ok(())
            );

            // 破坏跳过臂所需的条件析构。
            let mut missing_drop = flow_flags(input).map_err(|e| format!("{e:?}"))?;
            let exit_drops = missing_drop.returns.get_mut(&3).unwrap();
            exit_drops.retain(|slot| slot.always_owned);
            assert_eq!(
                flow_paths::verify_bounded_returns(input, &missing_drop, &cleanup.traces),
                Err(Failure::Invalid(
                    "cleanup flags differ from resource events"
                ))
            );

            // 破坏右侧交付后所需的清标志动作。
            let mut missing_clear = plan;
            for writes in missing_clear.writes.values_mut() {
                writes.retain(|w| w.owned);
            }
            assert_eq!(
                flow_paths::verify_bounded_returns(input, &missing_clear, &cleanup.traces),
                Err(Failure::Invalid(
                    "cleanup flags differ from resource events"
                ))
            );
            Ok(())
        })?;
    }

    // 不支持的短路初始化形态必须 fail-closed 拒绝降级。
    for unsupported in [
        short_circuit::source("val result = !flag && take(unrelated)"),
        short_circuit::source("val result = flag || !take(unrelated)"),
        short_circuit::source("val result = flag || take(original)")
            .replace("own item", "borrow item"),
        short_circuit::source("val result = flag && take(make())")
            + "\nfun make(): Resource = Resource(\"temp\")\n",
    ] {
        call_graph::with_source(&unsupported, |unit| {
            let body = unit.function("atJoin")?;
            let graph = body.project()?;
            body.verify(&graph)?;
            assert!(
                call_cleanup::lower(unit, "atJoin").is_err(),
                "unsupported short-circuit must fail closed:\n{unsupported}"
            );
            Ok(())
        })?;
    }
    Ok(())
}
