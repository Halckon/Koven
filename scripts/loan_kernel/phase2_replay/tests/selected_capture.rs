//! A03 的 CB-01 原件。投影先作判定，再与同轮公开事实对照。
#[allow(dead_code)]
mod call_graph;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use call_graph::{Body, Unit};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    diagnostic::{DiagnosticDetail, Severity},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, CompilationUnitOwnership, LoanKind,
        UnitCallArgumentOwnershipKind, UnitCallableOrigin,
        UnitClosureCaptureSource::Symbol,
        UnitDropPoint as Point,
        UnitDropTarget::Named,
        UnitIterationCleanupAction as Cleanup, UnitLoanAction, UnitLoanTarget,
        kernel_projection::{
            project_function,
            shadow::{ShadowOutcome, kernel_verdicts},
        },
    },
    parser::{Expression, FunctionBody, FunctionForm, Item, NameMarker, Statement, VariableKind},
    source::Span,
    type_checking::{ParameterMode, UnitCallTarget, UnitExpressionId},
};

use lang_frontend_kernel::Failure;

const REPEAT: &str = include_str!("selected_capture/cb01_selected_capture_repeat.ko");
const ESCAPE: &str = include_str!("selected_capture/cb01_selected_capture_escape_rejected.ko");

struct Arm {
    root: UnitSymbolId,
    holder: UnitSymbolId,
    lambda: UnitExpressionId,
    reference: Span,
    leaf: ExpressionId,
}

struct Selection {
    split: UnitExpressionId,
    arms: [Arm; 2],
    selected: UnitSymbolId,
    consumer: ExpressionId,
}

fn statements<'a>(body: &Body<'a>) -> Result<&'a [StatementId], String> {
    let f = body.facts();
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(block),
                ..
            },
        ..
    } = f.item(body.declaration().root())?
    else {
        return Err("missing function block".into());
    };
    f.block(*block)
}

// 原件依次声明两个根、两个 holder 与选择结果。用实际绑定和有序分支建立参考关系。
fn selection(body: &Body<'_>) -> Result<Selection, String> {
    let f = body.facts();
    let [a, b, left, right, choice, tail @ ..] = statements(body)? else {
        return Err("missing declarations".into());
    };
    let local = |statement| -> Result<_, String> {
        let Statement::LocalVariable { declaration } = f.statement(statement)?.payload() else {
            return Err("expected local".into());
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = f.item(*declaration)?
        else {
            return Err("expected immutable binding".into());
        };
        Ok((f.symbol_at(*name, SymbolKind::Variable)?, *initializer))
    };
    let (selected, split) = local(*choice)?;
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = f.expression(split)?.payload()
    else {
        return Err("missing binary selection".into());
    };
    assert_eq!(
        Some(f.named_symbol(*condition)?),
        body.signature().parameters()[0].symbol()
    );
    let emitter = host::function(f.names, "emit")?;
    let arm = |root, holder, branch| -> Result<Arm, String> {
        let (root, _) = local(root)?;
        let (holder, lambda) = local(holder)?;
        let leaf = f.expr_statement(branch)?;
        assert_eq!(f.named_symbol(leaf)?, holder);
        let Expression::Lambda {
            body,
            move_span: None,
            ..
        } = f.expression(lambda)?.payload()
        else {
            return Err("expected ordinary lambda".into());
        };
        let Statement::LambdaBody { elements } = f.statement(*body)?.payload() else {
            return Err("missing lambda body".into());
        };
        let [only] = elements.as_slice() else {
            return Err("expected one body statement".into());
        };
        let emit = f.expr_statement(*only)?;
        let target = f.typed.call(f.id(emit)).ok_or("missing emit target")?;
        assert_eq!(target.target(), UnitCallTarget::Declaration(emitter.id()));
        let Expression::Call { arguments, .. } = f.expression(emit)?.payload() else {
            return Err("expected capture use".into());
        };
        let [arg] = arguments.as_slice() else {
            return Err("expected one argument".into());
        };
        assert_eq!(f.named_symbol(arg.value)?, root);
        Ok(Arm {
            root,
            holder,
            lambda: f.id(lambda),
            reference: f.expression(arg.value)?.span(),
            leaf,
        })
    };
    let consumer = match tail {
        [exit] | [_, exit, _] => f.expr_statement(*exit)?,
        _ => return Err("unexpected continuation".into()),
    };
    Ok(Selection {
        split: f.id(split),
        arms: [arm(*a, *left, *then_branch)?, arm(*b, *right, *other)?],
        selected,
        consumer,
    })
}

fn check_call(
    unit: &Unit<'_>,
    choice: &Selection,
    owned: &CompilationUnitOwnership,
) -> Result<(), String> {
    let invoke = unit.function("invoke")?;
    let f = invoke.facts();
    let call = f.id(choice.consumer);
    let Expression::Call { arguments, .. } = f.expression(choice.consumer)?.payload() else {
        return Err("missing callback consumer".into());
    };
    let [_, argument] = arguments.as_slice() else {
        return Err("missing callback argument".into());
    };
    let arg = f.id(argument.value);
    assert_eq!(f.named_symbol(argument.value)?, choice.selected);
    let typed = f.typed.call(call).ok_or("missing typed call")?;
    assert_eq!(
        typed.target(),
        UnitCallTarget::Declaration(invoke.declaration().id())
    );
    let [_, formal] = invoke.signature().parameters() else {
        return Err("missing callback parameter".into());
    };
    let [_, actual] = typed.arguments() else {
        return Err("missing callback mapping".into());
    };
    assert_eq!((actual.argument_index(), actual.parameter_index()), (1, 1));
    assert_eq!(formal.mode(), ParameterMode::Borrow);
    assert_eq!(actual.mode(), formal.mode());
    assert_eq!(actual.parameter_type(), formal.ty());
    assert_eq!(f.typed.symbol_type(choice.selected), Some(formal.ty()));
    assert!(owned.call_site_was_entered(call) && owned.call_argument_completed(arg));
    assert_eq!(owned.call_may_dispatch(call), Some(true));
    let contracts = owned.call_argument_contracts_for(call).collect::<Vec<_>>();
    let [_, contract] = &contracts[..] else {
        return Err("missing call contract".into());
    };
    assert_eq!((contract.argument(), contract.parameter_index()), (arg, 1));
    assert_eq!(contract.kind(), UnitCallArgumentOwnershipKind::SharedLoan);
    assert_eq!(contract.parameter_type(), formal.ty());
    assert_eq!(contract.parameter_span(), Some(formal.span()));
    assert!(!contract.crosses_thread());
    // 两个间接调用点的 callee 都来自这个形参。静态调用点数不代表运行次数。
    let action = formal.symbol().ok_or("missing callback parameter")?;
    let branches = statements(&invoke)?;
    assert_eq!(branches.len(), 2);
    for &branch in branches {
        let Expression::If {
            then_branch,
            else_branch: None,
            ..
        } = f.expression(f.expr_statement(branch)?)?.payload()
        else {
            return Err("expected guarded invocation".into());
        };
        let (Statement::ControlBody { elements } | Statement::Block { elements }) =
            f.statement(*then_branch)?.payload()
        else {
            return Err("expected invocation block".into());
        };
        let [only] = elements.as_slice() else {
            return Err("expected one guarded statement".into());
        };
        let Statement::LocalVariable { declaration } = f.statement(*only)?.payload() else {
            return Err("missing callback result".into());
        };
        let Item::Variable { initializer, .. } = f.item(*declaration)? else {
            return Err("missing callback initializer".into());
        };
        let site = f.id(*initializer);
        let target = f.typed.call(site).ok_or("missing indirect target")?;
        assert_eq!(target.target(), UnitCallTarget::FunctionValue);
        assert!(owned.call_site_was_entered(site));
        assert_eq!(owned.call_may_dispatch(site), Some(true));
        let Expression::Call { callee, .. } = f.expression(*initializer)?.payload() else {
            return Err("missing indirect call".into());
        };
        assert_eq!(f.named_symbol(*callee)?, action);
        let origin = owned
            .callable_origin(f.id(*callee))
            .ok_or("missing callback origin")?;
        assert_eq!(origin.origin(), UnitCallableOrigin::Parameter(action));
    }

    // 异源合流不发布唯一来源。能核实未选环境收尾和 selected 实参借用，不能推出所选捕获何时结束。
    assert!(owned.callable_origin(choice.split).is_none() && owned.callable_origin(arg).is_none());
    let [catalog] = owned.loan_action_observations() else {
        return Err("missing action catalog".into());
    };
    assert_eq!(catalog.source(), f.unit);
    let cleanup = |at| {
        catalog
            .actions()
            .iter()
            .filter_map(|row| match row {
                UnitLoanAction::Cleanup { point, action } if *point == at => Some(action),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for (branch, skipped) in choice.arms.iter().rev().enumerate() {
        let at = Point::BranchEntry {
            control: choice.split,
            branch,
        };
        let actions = cleanup(at);
        let [
            Cleanup::EndCaptureLoan { closure, source },
            Cleanup::Drop(drop),
        ] = actions.as_slice()
        else {
            return Err("missing skipped environment cleanup".into());
        };
        assert_eq!((*closure, *source), (skipped.lambda, Symbol(skipped.root)));
        assert_eq!((drop.point(), drop.target()), (at, Named(skipped.holder)));
    }
    // 当前仅两个未选环境发布捕获结束。所选捕获的结束由影子推导，不能冒充已发布动作。
    assert_eq!(
        catalog
            .actions()
            .iter()
            .filter(|row| matches!(
                row,
                UnitLoanAction::Cleanup {
                    action: Cleanup::EndCaptureLoan { .. },
                    ..
                }
            ))
            .count(),
        2
    );
    let at = Point::CallReturn(call);
    // 只对同一实参和它的正常返回点检查表内顺序，不给不同分支排序。
    let actions = catalog
        .actions()
        .iter()
        .filter(|row| match row {
            UnitLoanAction::Begin(l) => l.argument() == arg,
            UnitLoanAction::Cleanup { point, .. } => *point == at,
            _ => false,
        })
        .collect::<Vec<_>>();
    let [
        UnitLoanAction::Begin(start),
        UnitLoanAction::Cleanup {
            action: Cleanup::EndCallLoan(loan),
            ..
        },
        UnitLoanAction::Cleanup {
            action: Cleanup::Drop(drop),
            ..
        },
    ] = actions.as_slice()
    else {
        return Err("expected selected borrow, end and drop in order".into());
    };
    assert_eq!(start, loan);
    assert_eq!(
        (loan.call(), loan.argument(), loan.kind()),
        (call, arg, LoanKind::Shared)
    );
    assert!(
        matches!(loan.target(), UnitLoanTarget::Place(p) if p.is_root() && p.root() == choice.selected)
    );
    assert_eq!(loan.parameter_span(), Some(formal.span()));
    assert_eq!(loan.begin_span(), f.expression(argument.value)?.span());
    assert_eq!(loan.end_span(), f.expression(choice.consumer)?.span());
    assert!(
        owned
            .loans()
            .iter()
            .filter(|l| l.argument() == arg)
            .eq([loan])
    );
    assert_eq!((drop.point(), drop.target()), (at, Named(choice.selected)));
    Ok(())
}

fn check(source: &str, function: &str, edit: impl FnOnce(&mut [Arm; 2])) -> Result<(), String> {
    call_graph::with_source(source, |unit| {
        let body = unit.function(function)?;
        let f = body.facts();
        let mut choice = selection(&body)?;
        edit(&mut choice.arms);
        let projection = project_function(source, f.ast, f.names, f.typed, body.declaration())?;
        assert!(projection.tracked > 0 && projection.single().is_err());
        let verdict = projection.check();
        let shadow = kernel_verdicts(
            unit.snapshot.sources(),
            &unit.snapshot.inputs(),
            f.names,
            f.typed,
            &[f.ast.source_id()],
        );
        let owned = unit.observe()?;
        let compared = shadow.compare(owned.diagnostics());
        assert!(
            compared.iter().all(|row| row.outcome
                == ShadowOutcome::Agree {
                    rejected: function == "escape" && row.name == function
                }),
            "{compared:?}"
        );
        assert_eq!(
            compared.iter().filter(|row| row.name == function).count(),
            1
        );
        assert!(owned.is_compatible_with(unit.validated));
        assert!(owned.deferred().is_empty());
        if function == "escape" {
            let Expression::Return {
                value: Some(value), ..
            } = f.expression(choice.consumer)?.payload()
            else {
                return Err("missing return".into());
            };
            assert_eq!(f.named_symbol(*value)?, choice.selected);
            let [error] = owned.diagnostics() else {
                return Err("expected one rejection".into());
            };
            assert_eq!(error.severity(), Severity::Error);
            assert_eq!(error.code().to_string(), "L0137");
            assert_eq!(error.primary_span(), f.expression(*value)?.span());
            let [DiagnosticDetail::Label(origin)] = error.details() else {
                return Err("missing formation".into());
            };
            let Err(Failure::Reject {
                code: "CLOSURE_ESCAPE",
                span,
                conflict: Some(formed),
                ..
            }) = verdict
            else {
                return Err(format!("expected escape with formation, got {verdict:?}"));
            };
            assert_eq!(
                (span.start, span.end),
                (error.primary_span().start(), error.primary_span().end())
            );
            assert_eq!(
                (formed.start, formed.end),
                (origin.span().start(), origin.span().end())
            );
            assert_eq!(origin.message(), "borrowed closure formed here");
            assert_eq!(
                origin.span(),
                f.expression(choice.arms[1].lambda.expression())?.span()
            );
            assert!(owned.captures().is_empty() && owned.callable_origins().is_empty());
            assert!(owned.loans().is_empty() && owned.drops().is_empty());
            assert!(owned.loan_action_observations().is_empty());
            return Ok(());
        }
        assert_eq!(verdict, Ok(()));
        assert!(owned.diagnostics().is_empty());
        for arm in &choice.arms {
            let origin = owned
                .callable_origin(f.id(arm.leaf))
                .ok_or("missing branch origin")?;
            if origin.origin() != UnitCallableOrigin::Lambda(arm.lambda) {
                return Err("different branch order".into());
            }
            assert_eq!(origin.span(), f.expression(arm.leaf)?.span());
            assert!(owned.lambda_was_entered(arm.lambda));
            let captures = owned.captures_of(arm.lambda).collect::<Vec<_>>();
            let [capture] = captures.as_slice() else {
                return Err("expected one capture".into());
            };
            if capture.source() != Symbol(arm.root) {
                return Err("different capture root".into());
            }
            assert_eq!(capture.reference_span(), arm.reference);
            assert_eq!(Some(capture.ty()), f.typed.symbol_type(arm.root));
            assert_eq!(capture.mode(), ClosureCaptureMode::Shared);
            assert_eq!(capture.effect(), ClosureCaptureEffect::Borrow);
            assert_eq!(capture.borrow_kind(), Some(LoanKind::Shared));
        }
        check_call(unit, &choice, &owned)?;
        owned.validate().map_err(|_| "invalid ownership")?;
        Ok(())
    })
}

#[test]
fn captured_roots_and_the_consumer_binding_are_checked_separately() -> Result<(), String> {
    check(REPEAT, "probe", |_| {})
}

#[test]
fn returning_the_selection_reports_the_exact_use_and_formation() -> Result<(), String> {
    check(ESCAPE, "escape", |_| {})
}

#[test]
fn ordinary_acceptance_does_not_prove_the_expected_root_or_arm_order() {
    // 只改参考关系，原件与同轮所有权检查保持不变。
    assert_eq!(
        check(REPEAT, "probe", |[left, right]| left.root = right.root),
        Err("different capture root".into())
    );
    assert_eq!(
        check(REPEAT, "probe", |[left, right]| std::mem::swap(
            &mut left.leaf,
            &mut right.leaf
        )),
        Err("different branch order".into())
    );
}

fn compare(source: &str, name: &str, expected: Option<&str>) -> Result<(), String> {
    call_graph::with_source(source, |unit| {
        let body = unit.function(name)?;
        let f = body.facts();
        let shadow = kernel_verdicts(
            unit.snapshot.sources(),
            &unit.snapshot.inputs(),
            f.names,
            f.typed,
            &[f.ast.source_id()],
        );
        let owned = unit.observe()?;
        // 不能用形成失败后的逃逸，或第二个根的冲突，代替正式检查首先报告的错误。
        let diagnostics = owned.diagnostics();
        let compared = shadow.compare(&diagnostics[..diagnostics.len().min(1)]);
        let result = compared
            .iter()
            .find(|r| r.name == name)
            .ok_or("missing verdict")?;
        assert_eq!(
            result.outcome,
            ShadowOutcome::Agree {
                rejected: expected.is_some()
            },
            "{source}\n{:?}",
            owned.diagnostics()
        );
        assert!(owned.deferred().is_empty(), "{source}");
        assert_eq!(
            owned
                .diagnostics()
                .first()
                .map(|d| d.code().to_string())
                .as_deref(),
            expected,
            "{source}"
        );
        Ok(())
    })
}

#[test]
fn earlier_capture_or_owner_rejections_precede_the_selected_escape() -> Result<(), String> {
    let source = format!("fun take(own item: Payload): Unit {{}}\n{ESCAPE}");
    for (a, b) in [("a", "b"), ("b", "a")] {
        let early = source.replace(
            "return selected",
            &format!("take({a})\n    take({b})\n    return selected"),
        );
        compare(&early, "escape", Some("L0135"))?;
        let moved = source.replace("val onLeft", &format!("take({a})\n    val onLeft"));
        compare(&moved, "escape", Some("L0131"))?;
    }
    compare(
        &source.replace("emit(a)", "take(a)"),
        "escape",
        Some("L0133"),
    )?;
    let reversed = ESCAPE.replace(
        "val onLeft: () -> Unit = { emit(a) }\n    val onRight: () -> Unit = { emit(b) }",
        "val onRight: () -> Unit = { emit(b) }\n    val onLeft: () -> Unit = { emit(a) }",
    );
    compare(&reversed, "escape", Some("L0137"))
}

#[test]
fn a_choice_after_a_nonreturning_statement_cannot_keep_a_capture_live() -> Result<(), String> {
    let source = format!("fun take(own item: Payload): Unit {{}}\n{REPEAT}");
    let before = |statement: &str| {
        source.replace(
            "val selected",
            &format!("take(a)\n    {statement}\n    val selected"),
        )
    };
    for exit in [
        "loop {}",
        "return",
        r#"error("stop")"#,
        "if (left) { loop {} } else { return }",
    ] {
        unproven(&before(exit), None)?;
    }
    for resumes in ["loop { break }", "if (left) { return }"] {
        compare(&before(resumes), "probe", Some("L0135"))?;
    }
    Ok(())
}

#[test]
fn early_exit_before_the_choice_requires_its_own_capture_end() -> Result<(), String> {
    let source = format!("fun take(own item: Payload): Unit {{}}\n{REPEAT}");
    for (root, exit) in [
        ("a", "return"),
        ("b", "return"),
        ("a", r#"error("stop")"#),
        ("a", "loop {}"),
        ("b", "loop { continue }"),
    ] {
        let input = source.replace(
            "val selected",
            &format!("if (left) {{ take({root}); {exit} }}\n    val selected"),
        );
        unproven(&input, None)?;
    }
    // 有可达 break 时仍能走到选择点，不能提前释放捕获。
    let resumes = source.replace(
        "val selected",
        "if (left) { take(a); loop { break } }\n    val selected",
    );
    compare(&resumes, "probe", Some("L0135"))
}

fn unproven(input: &str, code: Option<&str>) -> Result<(), String> {
    call_graph::with_source(input, |unit| {
        let body = unit.function("probe")?;
        let f = body.facts();
        let projected = project_function(input, f.ast, f.names, f.typed, body.declaration());
        let owned = unit.observe()?;
        assert!(owned.deferred().is_empty(), "{input}");
        assert_eq!(
            owned
                .diagnostics()
                .first()
                .map(|d| d.code().to_string())
                .as_deref(),
            code,
            "{input}"
        );
        assert!(
            projected.is_err(),
            "{input}\n实得 {:?}",
            projected.map(|p| p.check())
        );
        Ok(())
    })
}

#[test]
fn resolving_the_same_index_again_cannot_supply_a_capture_for_old_types() -> Result<(), String> {
    call_graph::with_source(REPEAT, |unit| {
        let body = unit.function("probe")?;
        let f = body.facts();
        let (environment, _) = lang_frontend::type_checking::standard_environments();
        let names = lang_frontend::name_resolution::resolve_compilation_unit_names(
            unit.snapshot.sources(),
            &unit.snapshot.inputs(),
            f.names.index(),
            &environment,
        )
        .map_err(host::message)?;
        let fresh = host::function(&names, "probe")?;
        assert_eq!(fresh.name_span(), body.declaration().name_span());
        assert!(project_function(REPEAT, f.ast, f.names, f.typed, body.declaration()).is_ok());
        assert!(project_function(REPEAT, f.ast, &names, f.typed, fresh).is_err());
        Ok(())
    })
}

#[test]
fn identical_text_from_a_different_source_map_cannot_prove_a_selection() -> Result<(), String> {
    for (source, function) in [(REPEAT, "probe"), (ESCAPE, "escape")] {
        host::with_source(source, |ast, names, typed| {
            let decl = host::function(names, function)?;
            host::with_source(source, |other_ast, other_names, other_types| {
                assert_ne!(ast.source_id(), other_ast.source_id());
                assert!(!typed.is_same_analysis(other_types));
                assert!(project_function(source, ast, names, other_types, decl).is_err());
                let other_decl = host::function(other_names, function)?;
                assert!(project_function(source, ast, names, typed, other_decl).is_err());
                Ok(())
            })
        })?;
    }
    Ok(())
}

#[test]
fn selected_environment_uses_real_symbols_and_parameter_order() -> Result<(), String> {
    let swap = |input: &str| {
        input
            .replace("onLeft else onRight", "onRight else onLeft")
            .replace("onRight", "firstAction")
            .replace("selected", "callback")
    };
    compare(&swap(ESCAPE), "escape", Some("L0137"))?;
    let original = swap(REPEAT).replace(
        "invoke(times, callback)",
        "invoke(action = callback, times = times)",
    );
    compare(&original, "probe", None)?;
    let direct = original.replace("invoke(action = callback, times = times)", "callback()");
    compare(&direct, "probe", None)?;
    let empty = REPEAT
        .replace("if (times > 0) { val first = action() }", "")
        .replace("if (times > 1) { val second = action() }", "");
    compare(&empty, "probe", None)?;
    let repeated = REPEAT
        .replace(
            "if (times > 0) { val first = action() }",
            "action()\n    action()",
        )
        .replace("if (times > 1) { val second = action() }", "action()");
    compare(&repeated, "probe", None)
}

#[test]
fn overlapping_captures_and_unrelated_loans_keep_the_first_origin() -> Result<(), String> {
    let source = format!("fun take(own item: Payload): Unit {{}}\n{REPEAT}");
    let early = source.replace(
        "invoke(times, selected)",
        "take(a)\n    invoke(times, selected)",
    );
    // 两个环境可借同一根，来源仍是各自的捕获引用。
    let same = early.replace("emit(b)", "emit(a)");
    compare(&same, "probe", Some("L0135"))?;
    let held = early
        .replace("val onLeft", "borrow val token = a.marker\n    val onLeft")
        .replace(
            "invoke(times, selected)",
            "invoke(times, selected)\n    println(token)",
        );
    compare(&held, "probe", Some("L0135"))?;
    // 同一访问有多个冲突来源时，前端在合流后优先真臂；逐路径计算的最早位置不一定相同。
    let swapped = same.replace("onLeft else onRight", "onRight else onLeft");
    let later = source
        .replace("val selected", "borrow val held = b\n    val selected")
        .replace(
            "invoke(times, selected)",
            "take(b)\n    invoke(times, selected)\n    emit(held)",
        );
    for input in [swapped, later] {
        unproven(&input, Some("L0135"))?;
        // 只读同一根无需在多个冲突来源间排序。
        compare(&input.replace("    take(", "    emit("), "probe", None)?;
    }
    Ok(())
}

#[test]
fn use_of_the_owner_is_checked_before_and_after_the_callback() -> Result<(), String> {
    let source = format!("fun take(own item: Payload): Unit {{}}\n{REPEAT}");
    let after = source.replace(
        "println(\"owners ${a.marker}/${b.marker}\")",
        "take(a)\n    take(b)",
    );
    compare(&after, "probe", None)?;
    for root in ["a", "b"] {
        let early = source.replace(
            "invoke(times, selected)",
            &format!("take({root})\n    invoke(times, selected)"),
        );
        compare(&early, "probe", Some("L0135"))?;
    }
    let held = source
        .replace("val onLeft", "borrow val held = a\n    val onLeft")
        .replace(
            "println(\"owners ${a.marker}/${b.marker}\")",
            "take(a)\n    emit(held)",
        );
    compare(&held, "probe", Some("L0135"))?;
    // 选中与未选的两个捕获都结束后，原本持有的第三个根仍须服从自己的借用。
    let other = held
        .replace(
            "borrow val held = a",
            "val c = Payload(\"other\")\n    borrow val held = c",
        )
        .replace("take(a)", "take(c)");
    compare(&other, "probe", Some("L0135"))
}

#[test]
fn unsupported_environment_or_continuation_still_exits_projection() -> Result<(), String> {
    for input in [
        REPEAT.replace("val selected", "var selected"),
        REPEAT.replace("action: () -> Unit", "own action: () -> Unit"),
        REPEAT.replace("{ emit(a) }", "move { emit(a) }"),
        REPEAT
            .replace(
                "val selected",
                "val third: () -> Unit = { emit(a) }\n    val selected",
            )
            .replace(
                "invoke(times, selected)",
                "invoke(times, selected)\n    third()",
            ),
        REPEAT.replace(
            "invoke(times, selected)",
            "val alias = selected\n    invoke(times, alias)",
        ),
        REPEAT.replace(
            "invoke(times, selected)",
            "if (left) { return }\n    invoke(times, selected)",
        ),
        REPEAT.replace(
            "invoke(times, selected)",
            "invoke(times, selected)\n    onRight()",
        ),
        REPEAT.replace(
            "invoke(times, selected)",
            "invoke(times, selected)\n    selected()",
        ),
        REPEAT.replace("emit(a)", "emit(a); emit(b)"),
        // 回调在首次调用时终止，无法依赖正常返回继续下一次调用和环境释放。
        REPEAT.replace("emit(a)", r#"emit(a); error("stop")"#),
        REPEAT.replace("emit(a)", "emit(a); loop {}"),
        // 只跟踪到一个移动专属根也可能另有只读 Copyable 捕获。
        REPEAT.replace("emit(a)", r#"emit(a); println("${times}")"#),
        REPEAT.replace("times > 1", "times > 0"),
        REPEAT.replace("val second = action()", "val second = println(\"skip\")"),
    ] {
        call_graph::with_source(&input, |unit| {
            let body = unit.function("probe")?;
            let f = body.facts();
            assert!(
                project_function(&input, f.ast, f.names, f.typed, body.declaration()).is_err(),
                "{input}"
            );
            Ok(())
        })?;
    }
    Ok(())
}
