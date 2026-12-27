//! SPEC-1438：原单元的正式结果和只读回放证据必须分开。成功也不产生可执行能力。
#[path = "matrix.rs"]
mod matrix;
#[path = "multifile.rs"]
mod multifile;
#[path = "sequence.rs"]
mod sequence;

use super::*;
use lang_frontend::{
    analysis::UnitNameSnapshot,
    ownership_checking::{
        CompilationUnitOwnership, kernel_projection::shadow::k02::K02ShadowFunction,
    },
    source::SourceId,
    type_checking::CompilationUnitTypes,
};

// 同一轮 typed 结果可以多次检查所有权。每行单独保留产生它的分析，防止混入旧行。
struct Observation<'a> {
    analysis: &'a CompilationUnitOwnership,
    row: K02ShadowFunction,
}

fn shadow<'a>(
    unit: &call_graph::Unit<'_>,
    owned: &'a CompilationUnitOwnership,
) -> Vec<Observation<'a>> {
    let snapshot = unit.snapshot;
    shadow_for(
        snapshot,
        unit.validated.types(),
        &[snapshot.parsed_files()[0].source_id()],
        owned,
    )
}

fn shadow_for<'a>(
    snapshot: &UnitNameSnapshot,
    typed: &CompilationUnitTypes,
    users: &[SourceId],
    owned: &'a CompilationUnitOwnership,
) -> Vec<Observation<'a>> {
    k02_shadow_compare(
        snapshot.sources(),
        &snapshot.inputs(),
        snapshot.names(),
        typed,
        users,
        owned,
    )
    .into_iter()
    .map(|row| Observation {
        analysis: owned,
        row,
    })
    .collect()
}

// 只读评审的最小单位是整份源码。没有按函数提交、拼接诊断或补写清理表的出口。
fn review<'a>(
    unit: &call_graph::Unit<'_>,
    owned: &'a CompilationUnitOwnership,
    rows: &[Observation<'_>],
) -> Result<Vec<Evidence>, (&'a CompilationUnitOwnership, String)> {
    let evaluate = || -> Result<Vec<Evidence>, String> {
        let ast = unit.snapshot.parsed_files()[0].ast();
        let source = ast.source_id();
        let text = unit
            .snapshot
            .sources()
            .source_text(source)
            .map_err(host::message)?;
        let mut names = vec![];
        for Observation { analysis, row } in rows {
            let body = unit.function(&row.name)?;
            let (_, span) = source_and_declaration(unit, &body)?;
            if row.source != source || (row.start, row.end) != (span.start(), span.end()) {
                return Err("foreign comparison".into());
            }
            if !owned.is_same_analysis(analysis) {
                return Err("foreign ownership analysis".into());
            }
            if scope(ast, span) != Required {
                return Err("outside straight-line scope".into());
            }
            names.push(row.name.as_str());
        }

        // 旧清单锁定分母，不能用影子自己提供的行推导本轮应比较的声明。
        let input = fingerprint(text);
        let [accepted, rejected, _] = manifest();
        let case = match text {
            ACCEPTED => accepted,
            REJECTED => rejected,
            _ if !owned.diagnostics().is_empty() => return Err("frontend rejected unit".into()),
            _ => return Err("unknown unit".into()),
        };
        if input != case.input {
            return Err("unknown unit".into());
        }
        if rows.len() < case.rows.len() {
            return Err("incomplete comparison".into());
        }
        if rows.len() != case.rows.len()
            || rows.iter().zip(&case.rows).any(
                |(Observation { row, .. }, (name, scope, expected))| {
                    row.name != *name || *scope != Required || row.outcome != *expected
                },
            )
        {
            return Err("different comparison".into());
        }
        let evidence = compare_product(unit, &references(unit, &names)?, owned.clone())?;
        let checked: Vec<_> = names
            .into_iter()
            .zip(&evidence)
            .map(|(name, &outcome)| (case.path.as_str(), name, Verified { input, outcome }))
            .collect();
        let complete = admitted(std::slice::from_ref(&case), &checked);
        // SPEC-1467：只有原单元完整重放才能说明诊断一致。缺少正式清理表仍须整体回退。
        if complete && owned.diagnostics().is_empty() {
            Ok(evidence)
        } else if !complete && evidence == [MissingUnitDrops, Rejected(1), Rejected(2)] {
            Err("diagnostics agree but take lacks UnitDrops".into())
        } else {
            Err("missing independent evidence".into())
        }
    };
    evaluate().map_err(|reason| (owned, reason))
}

fn retained<'a>(
    unit: &call_graph::Unit<'_>,
    owned: &'a CompilationUnitOwnership,
    rows: &[Observation<'_>],
    reason: &str,
) -> &'a CompilationUnitOwnership {
    let original = owned.clone();
    let (old, actual) =
        review(unit, owned, rows).expect_err("must retain the entire frontend product");
    assert_eq!(actual, reason);
    assert!(old.is_same_analysis(&original));
    assert_eq!(old, &original);
    old
}

// 检查基础 Unit 能力和公开的执行事实。恢复用的绑定、调用合同仍可查询。
fn assert_unpublished(old: &CompilationUnitOwnership) {
    let recovered = old
        .clone()
        .validate()
        .expect_err("diagnosed unit granted execution");
    assert!(recovered.is_same_analysis(old));
    assert_eq!(&*recovered, old);
    assert!(old.deferred().is_empty());
    assert!(old.formed_owned_locals().is_empty());
    assert!(old.value_deliveries().is_empty());
    assert!(old.drops().is_empty());
    assert!(old.construction_plans().is_empty());
    assert!(old.owner_observations().is_empty());
    assert!(old.loan_action_observations().is_empty());
    assert!(old.conditional_receiver_drops().is_empty());
    assert!(old.conditional_receiver_deliveries().is_empty());
    assert!(old.receiver_facts().is_empty());
    assert!(old.delegations().is_empty());
    assert!(old.call_receiver_contracts().is_empty());
    assert!(old.captures().is_empty());
    assert!(old.closures().is_empty());
    assert!(old.callable_origins().is_empty());
    assert!(old.pointer_callable_returns().is_empty());
    assert!(old.closure_callable_returns().is_empty());
    assert!(old.interpolation_evaluations().is_empty());
    assert!(old.borrow_return_origins().is_empty());
    for arg in old.call_argument_contracts() {
        assert!(old.transferability(arg.parameter_type()).is_some());
        assert!(!old.call_site_was_entered(arg.call()));
        assert!(!old.call_argument_completed(arg.argument()));
        assert_eq!(old.call_may_dispatch(arg.call()), None);
        assert!(old.return_borrow_retirements_at(arg.call()).is_empty());
    }
    assert_eq!(old.borrow_results(), &Default::default());
    assert!(old.borrow_call_handoffs().is_empty());
    assert!(old.borrow_call_transports().is_empty());
    assert!(old.borrow_binding_transports().is_empty());
    assert!(old.borrow_forward_transports().is_empty());
    assert!(old.loans().is_empty());
    assert!(old.direct_call_loan_ends().is_empty());
    assert!(old.class_result_argument_unwinds().is_empty());
    assert!(old.singleton_temporary_argument_unwinds().is_empty());
    assert!(old.string_clone_loan_ends().is_empty());
    assert!(old.borrow_call_prefix_ends().is_empty());
    assert!(old.exclusive_call_prefix_ends().is_empty());
    assert!(old.receiver_call_prefix_ends().is_empty());
    assert!(old.receiver_call_return_ends().is_empty());
    assert!(old.string_effects().is_empty());
    assert!(old.rc_effects().is_empty());
    assert!(old.ownership_primitives().is_empty());
    assert!(old.field_replacements().is_empty());
    assert!(old.non_null_assertions().is_empty());
    assert!(old.nullable_whens().is_empty());
    assert!(old.iterations().is_empty());
    assert!(old.map_iterations().is_empty());
    assert!(old.no_carry_loops().is_empty());
    assert!(old.no_carry_branches().is_empty());
    assert!(old.no_carry_break_branches().is_empty());
    assert!(old.no_carry_break_prefixes().is_empty());
    assert!(old.no_carry_counter_branches().is_empty());
    assert!(old.no_carry_counter_break_branches().is_empty());
    assert!(old.no_carry_prefix_counter_breaks().is_empty());
}

#[test]
fn rejected_unit_retains_the_original_product_without_execution() -> Result<(), String> {
    with_source(REJECTED, |unit| {
        let owned = unit.observe()?;
        let rows = shadow(unit, &owned);
        assert_eq!(rows[0].row.outcome, AgreeAcceptedWithoutUnitDrops);
        let old = retained(
            unit,
            &owned,
            &rows,
            "diagnostics agree but take lacks UnitDrops",
        );
        assert_eq!(old.bindings().len(), 1);
        assert_eq!(old.call_argument_contracts().len(), 6);
        assert_unpublished(old);
        Ok(())
    })
}

#[test]
fn rejected_unit_requires_all_current_rows_before_reporting_agreement() -> Result<(), String> {
    with_source(REJECTED, |unit| {
        let first = unit.observe()?;
        let owned = unit.observe()?;
        let mut rows = shadow(unit, &owned);
        let mut previous = shadow(unit, &first);
        assert_eq!(rows[2].row, previous[2].row);
        std::mem::swap(&mut rows[2], &mut previous[2]);
        retained(unit, &owned, &rows, "foreign ownership analysis");
        std::mem::swap(&mut rows[2], &mut previous[2]);
        for incomplete in [&rows[1..], &rows[..2]] {
            retained(unit, &owned, incomplete, "incomplete comparison");
        }
        // 拆出的 take 有清理表，不能靠挪用其结论补齐原单元。
        rows[0].row.outcome = replay("isolated.ko", isolated_source()).rows.remove(0).2;
        retained(unit, &owned, &rows, "different comparison");
        rows[0].row.outcome = AgreeAcceptedWithoutUnitDrops;
        // 两条诊断行的总数不变，也不能掩盖每个声明上的错误数量不同。
        rows[1].row.outcome = AgreeDiagnostics { rejected_count: 2 };
        rows[2].row.outcome = AgreeDiagnostics { rejected_count: 1 };
        retained(unit, &owned, &rows, "different comparison");
        Ok(())
    })
}

#[test]
fn changed_rejected_source_cannot_inherit_the_original_review() -> Result<(), String> {
    let changed = REJECTED.replace("Handle(2)", "Handle(3)");
    let [_, expected, _] = manifest();
    assert_eq!(replay(&expected.path, &changed).rows, expected.rows);
    with_source(&changed, |unit| {
        let owned = unit.observe()?;
        retained(
            unit,
            &owned,
            &shadow(unit, &owned),
            "frontend rejected unit",
        );
        Ok(())
    })
}

#[test]
fn a_matching_prefix_cannot_substitute_for_the_complete_unit() -> Result<(), String> {
    with_source(ACCEPTED, |unit| {
        let owned = unit.observe()?;
        let rows = shadow(unit, &owned);
        assert_eq!(
            review(unit, &owned, &rows).map_err(|(_, e)| e)?,
            [Checked(1), NoDropDue(1), NoDropDue(2), Checked(3)]
        );
        retained(unit, &owned, &rows[..3], "incomplete comparison");
        Ok(())
    })
}

#[test]
fn one_late_rejection_also_withholds_earlier_moves_and_drops() -> Result<(), String> {
    let source = ACCEPTED.replace("    val kept", "    take(h)\n    take(h)\n    val kept");
    with_source(&source, |unit| {
        let expected = references(
            unit,
            &["take", "consumeWhole", "reinitialize", "multipleLocals"],
        )?;
        let owned = unit.observe()?;
        let mut rows = shadow(unit, &owned);
        assert_eq!(rows[3].row.outcome, AgreeDiagnostics { rejected_count: 1 });
        assert_eq!(owned.diagnostics().len(), 1);
        let old = retained(unit, &owned, &rows, "frontend rejected unit");
        assert_unpublished(old);
        assert_eq!(
            compare_product(unit, &expected, old.clone())?,
            [
                MissingUnitDrops,
                MissingUnitDrops,
                MissingUnitDrops,
                Rejected(1)
            ]
        );
        // 影子即使隐去唯一的错误，也没有权力清除前端诊断。
        rows.pop();
        retained(unit, &owned, &rows, "frontend rejected unit");
        Ok(())
    })
}

#[test]
fn wider_shadow_agreement_does_not_admit_a_mixed_unit() -> Result<(), String> {
    let mixed = format!("{ACCEPTED}\nfun field(own h: Handle): Int = h.id\n");
    with_source(&mixed, |unit| {
        let owned = unit.observe()?;
        let rows = shadow(unit, &owned);
        assert_eq!(rows.len(), 5);
        assert!(
            rows.iter().all(|observation| matches!(
                observation.row.outcome,
                AgreeAcceptedAndCleanup { .. }
            ))
        );
        let old = retained(unit, &owned, &rows, "outside straight-line scope");
        assert!(old.clone().validate().is_ok());
        assert!(!old.drops().is_empty());
        retained(unit, &owned, &rows[..4], "unknown unit");
        Ok(())
    })
}

#[test]
fn failed_or_foreign_shadow_keeps_all_old_facts_even_for_a_valid_unit() -> Result<(), String> {
    with_source(ACCEPTED, |unit| {
        let owned = unit.observe()?;
        let mut rows = shadow(unit, &owned);
        with_source(ACCEPTED, |other| {
            let other_owned = other.observe()?;
            let foreign = shadow(other, &other_owned);
            assert_eq!(foreign[0].row.outcome, rows[0].row.outcome);
            retained(unit, &owned, &foreign, "foreign comparison");
            Ok(())
        })?;
        let loan = with_source(include_str!("excluded.ko"), |other| {
            projected(other, &other.function("loan")?)
        })?;
        let unsupported = linear_diagnostics(&loan.input).unwrap_err();
        assert!(matches!(
            unsupported,
            lang_frontend_kernel::Failure::Unsupported(_)
        ));
        let mut input = projected(unit, &unit.function("multipleLocals")?)?.input;
        input.source_len = 0;
        let failure = linear_diagnostics(&input).unwrap_err();
        assert!(matches!(failure, lang_frontend_kernel::Failure::Invalid(_)));
        retained(unit, &owned, &[], "incomplete comparison");
        let reason = "different comparison";
        rows.swap(1, 2);
        retained(unit, &owned, &rows, reason);
        rows.swap(1, 2);
        for fault in [
            K02Outcome::KernelFailed {
                reason: format!("{failure:?}"),
            },
            K02Outcome::FrontendUnsupported,
            K02Outcome::OutOfK02Scope {
                reason: format!("{unsupported:?}"),
            },
            AgreeAcceptedWithoutUnitDrops,
            K02Outcome::VerdictDiffers {
                kernel_rejected: true,
                frontend_rejected: false,
            },
            K02Outcome::CleanupDiffers {
                kernel_lexical: vec![],
                frontend_lexical: vec![owned.bindings()[0].symbol()],
                kernel_immediate: vec![],
                frontend_immediate: vec![],
            },
        ] {
            rows[3].row.outcome = fault;
            let old = retained(unit, &owned, &rows, reason);
            assert_eq!(old.drops().len(), 4);
            assert_eq!(old.value_deliveries().len(), 3);
            assert!(old.clone().validate().is_ok());
        }
        Ok(())
    })
}

#[test]
fn a_second_ownership_pass_over_the_same_types_needs_fresh_evidence() -> Result<(), String> {
    with_source(ACCEPTED, |unit| {
        let first = unit.observe()?;
        let second = unit.observe()?;
        assert!(!first.is_same_analysis(&second));
        let mut previous = shadow(unit, &first);
        let mut current = shadow(unit, &second);
        review(unit, &second, &current).map_err(|(_, e)| e)?;
        retained(unit, &second, &previous, "foreign ownership analysis");
        assert_eq!(current[3].row, previous[3].row);
        std::mem::swap(&mut current[3], &mut previous[3]);
        retained(unit, &second, &current, "foreign ownership analysis");
        Ok(())
    })
}
