//! A03 的 CB-01 原件。只对照同轮公开事实，不提供合流后的动态环境或原生执行证明。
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
        UnitCallArgumentOwnershipKind, UnitCallableOrigin, UnitClosureCaptureSource::Symbol,
        UnitDropPoint as Point, UnitDropTarget::Named, UnitIterationCleanupAction as Cleanup,
        UnitLoanAction, UnitLoanTarget, kernel_projection::project_function,
    },
    parser::{Expression, FunctionBody, FunctionForm, Item, NameMarker, Statement, VariableKind},
    source::Span,
    type_checking::{ParameterMode, UnitCallTarget, UnitExpressionId},
};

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
        assert_eq!(
            project_function(source, f.ast, f.names, f.typed, body.declaration())
                .err()
                .as_deref(),
            Some("general: closure local used outside a call")
        );
        let owned = unit.observe()?;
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
