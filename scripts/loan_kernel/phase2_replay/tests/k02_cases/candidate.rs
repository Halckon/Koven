//! 只在离线宿主构造直线整根消费的候选，不读取正式所有权产物。
use super::*;
use lang_frontend::{
    diagnostic::{Diagnostic as Structured, Severity, codes},
    name_resolution::UnitReferenceTarget,
};
use lang_frontend_kernel::input::Statement as KernelStep;
use lang_frontend_kernel::ownership::linear_binding_diagnostics;

// Transfer 仅记录右值的内部名称区间。由同轮局部声明取回绑定目标。
fn binding_at(
    f: &output_host::Source<'_>,
    at: Site,
) -> Result<(Span, lang_frontend::ast::ExpressionId, bool), String> {
    for (_, node) in f.ast.items().iter() {
        if let Item::Variable {
            name: NameMarker::Present(name),
            initializer,
            kind,
            ..
        } = *node.payload()
            && kind.borrow_marker().is_none()
        {
            let value = f.ungroup(initializer)?;
            if bytes(f.expression(value)?.span()) == at {
                return Ok((name, value, kind == VariableKind::Var));
            }
        }
    }
    Err("missing local transfer".into())
}

// 失败的右值不产生调用交付，必须保留原来的移出位置，不能附加形参。
fn failed_transfer(
    f: &output_host::Source<'_>,
    input: &Input,
    error: &LinearRejection,
    step: &KernelStep,
    before: &[KernelStep],
) -> Result<(Span, UnitSymbolId, Option<Span>), String> {
    let (value, target, to, mutable, assignment) = match step.op {
        Op::Transfer { to, .. } => {
            let (name, value, mutable) = binding_at(f, step.span)?;
            // 当前切片无临时槽，形参与每个局部按声明顺序分配新槽。
            let next = before
                .iter()
                .filter(|s| matches!(s.op, Op::Init(_) | Op::Transfer { .. }))
                .count();
            if next != to {
                return Err("different destination of local binding".into());
            }
            (
                value,
                f.symbol_at(name, SymbolKind::Variable)?,
                to,
                mutable,
                None,
            )
        }
        Op::ReplaceFrom { to, .. } => {
            let (lhs, rhs) = f
                .ast
                .expressions()
                .iter()
                .find_map(|(_, node)| {
                    if let Expression::Assignment { target, value, .. } = *node.payload()
                        && bytes(node.span()) == step.span
                    {
                        Some((target, value))
                    } else {
                        None
                    }
                })
                .ok_or("missing assignment")?;
            let target = f.named_symbol(lhs)?;
            check_root(f, before, to, target)?;
            let at = bytes(f.expression(lhs)?.span());
            (f.ungroup(rhs)?, target, to, true, Some((step.span, at)))
        }
        _ => return Err("unsupported non-call rejection".into()),
    };
    let symbol = f.named_symbol(value)?;
    let operand = f.expression(value)?.span();
    check_root(f, before, error.local, symbol)?;
    let src = input.locals.get(error.local).ok_or("missing source slot")?;
    let dst = input.locals.get(to).ok_or("missing target slot")?;
    let ty = f.typed.symbol_type(symbol).ok_or("untyped transfer")?;
    if bytes(operand) != error.span
        || !transfer_matches(step, error.local, to, error.span, assignment)
        || src.root != Root::Owned
        || dst.root != Root::Owned
        || src.scoped
        || dst.scoped
        || src.ty != dst.ty
        || dst.mutable != mutable
        || f.typed.symbol_type(target) != Some(ty)
        || input.types.get(src.ty) != Some(&host::type_class(f.typed, ty)?)
    {
        return Err("different whole transfer".into());
    }
    Ok((operand, symbol, None))
}

// 沿本函数的首次建槽核对声明。整根转移只带右值位置，需要经初始化表达式取回左侧名字。
fn check_root(
    f: &output_host::Source<'_>,
    steps: &[KernelStep],
    local: usize,
    symbol: UnitSymbolId,
) -> Result<(), String> {
    let name = f.names.source_units()[f.unit.index()]
        .resolution()
        .symbols()
        .iter()
        .find(|s| UnitSymbolId::new(f.unit, s.id()) == symbol)
        .ok_or("missing local declaration")?
        .span();
    for step in steps {
        match step.op {
            Op::Init(slot) if slot == local => {
                if step.span.start <= name.start() && name.end() <= step.span.end {
                    return Ok(());
                }
                break;
            }
            Op::Transfer { to, .. } if to == local => {
                if binding_at(f, step.span)?.0 == name {
                    return Ok(());
                }
                break;
            }
            _ => {}
        }
    }
    Err("different root declaration".into())
}

// 内核只提供字节坐标。按本次调用点取回已选形参，不能复用首次移出所选的形参。
fn selected(
    f: &output_host::Source<'_>,
    input: &Input,
    error: &LinearRejection,
) -> Result<(Span, UnitSymbolId, Option<Span>), String> {
    let [block] = input.blocks.as_slice() else {
        return Err("expected straight-line input".into());
    };
    let step = block
        .statements
        .get(error.statement)
        .ok_or("missing rejected statement")?;
    let Op::CallUnit {
        arguments,
        callee,
        reserved_receiver: false,
    } = &step.op
    else {
        return failed_transfer(f, input, error, step, &block.statements[..error.statement]);
    };
    let (expr, args) = f
        .ast
        .expressions()
        .iter()
        .find_map(|(expr, node)| {
            if let Expression::Call { arguments, .. } = node.payload()
                && bytes(node.span()) == step.span
            {
                Some((expr, arguments.as_slice()))
            } else {
                None
            }
        })
        .ok_or("missing source call")?;
    let call = f.typed.call(f.id(expr)).ok_or("missing selected call")?;
    let UnitCallTarget::Declaration(id) = call.target() else {
        return Err("expected a directly selected declaration".into());
    };
    let modes = input
        .callees
        .get(*callee)
        .ok_or("missing kernel signature")?;
    let signature = f
        .typed
        .signatures()
        .declaration(id)
        .and_then(|s| s.callable())
        .ok_or("missing signature")?;
    if call.receiver().is_some()
        || arguments.len() != args.len()
        || args.len() != call.arguments().len()
        || args.len() != modes.len()
    {
        return Err("different call argument list".into());
    }
    // 按源码顺序逐项核对操作数，用定型映射取声明下标。同一根可能被多次使用。
    let mut selected = None;
    for (index, actual) in args.iter().enumerate() {
        let arg = &arguments[index];
        let binding = call.arguments()[index];
        let formal = signature
            .parameters()
            .get(binding.parameter_index())
            .ok_or("missing formal")?;
        let operand = f.expression(actual.value)?.span();
        let symbol = f.named_symbol(actual.value)?;
        if bytes(operand) != arg.span
            || binding.argument_index() != index
            || modes[index].mode != Mode::Own
            || input
                .locals
                .get(arg.local)
                .is_none_or(|s| s.ty != modes[index].ty)
            || binding.mode() != ParameterMode::Value
            || arg.receiver
            || arg.field.is_some()
            || arg.element.is_some()
            || arg.name.is_some()
            || formal.mode() != binding.mode()
            || binding.parameter_type() != formal.ty()
            || f.typed.symbol_type(symbol) != Some(formal.ty())
        {
            return Err("different source operand or signature".into());
        }
        check_root(f, &block.statements[..error.statement], arg.local, symbol)?;
        if arg.span == error.span {
            if arg.local != error.local || selected.is_some() {
                return Err("ambiguous rejected operand".into());
            }
            selected = Some((operand, symbol, Some(formal.span())));
        }
    }
    selected.ok_or_else(|| "missing rejected operand".into())
}

// 构造入口自己取得整份拒绝序列。调用方不能截断或挑选证据，参考侧复用同一结果。
pub(super) fn replay(
    sources: &SourceMap,
    f: &output_host::Source<'_>,
    input: &Input,
) -> Result<(Vec<LinearRejection>, Vec<Structured>), String> {
    // 两个宿主都从同轮快照创建 Source；中立字节范围还须属于该源文件。
    if f.names
        .index()
        .source_units()
        .get(f.unit.index())
        .is_none_or(|s| s.source_id() != f.ast.source_id())
        || sources
            .source_text(f.ast.source_id())
            .map_err(host::message)?
            .len()
            != input.source_len
    {
        return Err("foreign diagnostic input".into());
    }
    let errors = linear_binding_diagnostics(input).map_err(|e| format!("{e:?}"))?;
    let candidate = render_all(sources, f, input, &errors)?;
    Ok((errors, candidate))
}

fn render_all(
    sources: &SourceMap,
    f: &output_host::Source<'_>,
    input: &Input,
    errors: &[LinearRejection],
) -> Result<Vec<Structured>, String> {
    if errors.is_empty() {
        return Ok(Vec::new());
    }
    let code = codes::catalog()
        .and_then(|catalog| catalog.resolve("L0131"))
        .map_err(host::message)?;
    let mut result = Vec::new();
    let mut previous = None;
    for (index, error) in errors.iter().enumerate() {
        let order = (error.statement, error.span.start);
        if error.code != "MOVE_UNAVAILABLE"
            || error.conflict.is_some()
            || previous.is_some_and(|i| i >= order)
        {
            return Err("unsupported or unordered candidate rejection".into());
        }
        let (operand, symbol, formal) = selected(f, input, error)?;
        let origin = error.prior_move.ok_or("missing prior move")?;
        let prior = sources
            .span(f.ast.source_id(), origin.start, origin.end)
            .map_err(host::message)?;
        let [reference] = f.names.references_at(f.unit, prior) else {
            return Err("missing prior reference".into());
        };
        if prior.end() > operand.start()
            || errors[..index].iter().any(|failed| failed.span == origin)
            || reference.target() != &UnitReferenceTarget::Symbol(symbol)
        {
            return Err("different prior move".into());
        }
        let mut diagnostic = Structured::new(
            sources,
            Severity::Error,
            code,
            "use of moved value",
            operand,
        )
        .map_err(host::message)?;
        diagnostic
            .add_label(sources, prior, "value was moved here")
            .map_err(host::message)?;
        if let Some(formal) = formal {
            diagnostic
                .add_label(sources, formal, "selected parameter declared here")
                .map_err(host::message)?;
        }
        result.push(diagnostic);
        previous = Some(order);
    }
    Ok(result)
}

#[test]
fn structured_diagnostics_must_match_before_retaining_the_rejected_unit() -> Result<(), String> {
    with_source(REJECTED, |unit| {
        let mut rows = references(unit, &["take", "repeatedMove", "interleavedErrors"])?;
        let owned = unit.observe()?;
        let observed: Vec<_> = rows.iter().flat_map(|row| &row.candidate).collect();
        assert_eq!(observed.len(), 3);
        assert!(observed.into_iter().eq(owned.diagnostics()));
        for n in [1, 0] {
            let removed = rows[2].candidate.split_off(n);
            assert!(compare_product(unit, &rows, owned.clone()).is_err());
            rows[2].candidate.extend(removed);
        }
        // 代码和全部位置不变，额外的说明仍是可观察的差异。
        rows[2].candidate[1]
            .add_note("unexpected note")
            .map_err(host::message)?;
        assert!(compare_product(unit, &rows, owned).is_err());
        Ok(())
    })
}

#[test]
fn a_bad_later_rejection_cannot_supply_a_partial_candidate() -> Result<(), String> {
    with_source(REJECTED, |unit| {
        let body = unit.function("interleavedErrors")?;
        let input = projected(unit, &body)?.input;
        let errors = linear_diagnostics(&input).map_err(|e| format!("{e:?}"))?;
        let [first, _] = errors.as_slice() else {
            return Err("expected two moved operands".into());
        };
        let render = |rows: &[LinearRejection]| {
            render_all(unit.snapshot.sources(), body.facts(), &input, rows)
        };
        assert_eq!(render(&errors)?.len(), 2);
        for fault in [
            None,
            first.prior_move, // 同类型的另一个实例，不能当作本次移出根。
            Some(first.span),
        ] {
            let mut invalid = errors.clone();
            invalid[1].prior_move = fault;
            assert!(render(&invalid).is_err());
        }
        let mut invalid = errors.clone();
        invalid[1].statement = usize::MAX;
        assert!(render(&invalid).is_err());
        let mut reversed = errors;
        reversed.reverse();
        assert!(render(&reversed).is_err());
        Ok(())
    })
}

#[test]
fn matching_flattened_sequence_cannot_move_a_diagnostic_across_functions() -> Result<(), String> {
    with_source(REJECTED, |unit| {
        let mut rows = references(unit, &["take", "repeatedMove", "interleavedErrors"])?;
        let owned = unit.observe()?;
        // 诊断总数、顺序和文本都不变，只调整前后两个函数的边界。
        let shifted = rows[2].candidate.remove(0);
        rows[1].candidate.push(shifted);
        assert!(
            rows.iter()
                .flat_map(|row| &row.candidate)
                .eq(owned.diagnostics())
        );
        assert!(compare_product(unit, &rows, owned).is_err());
        Ok(())
    })
}

#[test]
fn equal_diagnostics_cannot_hide_a_different_consumed_root() -> Result<(), String> {
    let text = "class Handle(val id: Int) { deinit() {} }
fun send(own a: Handle, own b: Handle, own c: Handle): Unit {}
fun caller(): Unit {
    val x = Handle(1)
    val y = Handle(2)
    send(c = x, b = x, a = x)
}";
    with_source(text, |unit| {
        let body = unit.function("caller")?;
        let mut input = projected(unit, &body)?.input;
        let run = |input: &Input| replay(unit.snapshot.sources(), body.facts(), input);
        let (errors, diagnostics) = run(&input)?;
        assert_eq!(diagnostics, unit.observe()?.diagnostics());
        assert_eq!(errors.len(), 2);
        let Op::CallUnit { arguments, .. } =
            &mut input.blocks[input.entry].statements[errors[0].statement].op
        else {
            return Err("expected direct call".into());
        };
        for arg in arguments {
            assert_eq!(arg.local, 0);
            arg.local = 1;
        }
        assert!(run(&input).is_err(), "same spans but different local");
        Ok(())
    })
}

#[test]
fn already_moved_root_cannot_be_moved_again_by_the_first_argument() -> Result<(), String> {
    let text = "class Handle(val id: Int) { deinit() {} }
fun take(own a: Handle): Unit {}
fun send(own a: Handle, own b: Handle): Unit {}
fun caller(own x: Handle): Unit { take(x)
    send(x, x) }";
    with_source(text, |unit| {
        let body = unit.function("caller")?;
        let input = projected(unit, &body)?.input;
        let sources = unit.snapshot.sources();
        let (mut errors, diagnostics) = replay(sources, body.facts(), &input)?;
        assert_eq!(diagnostics, unit.observe()?.diagnostics());
        assert_eq!(errors.len(), 2);
        assert_eq!(errors[0].prior_move, errors[1].prior_move);
        errors[1].prior_move = Some(errors[0].span);
        assert!(render_all(sources, body.facts(), &input, &errors).is_err());
        Ok(())
    })
}

#[test]
fn same_call_rejections_must_retain_distinct_operand_positions() -> Result<(), String> {
    let text = "class Handle(val id: Int) { deinit() {} }
fun send(own a: Handle, own b: Handle, own c: Handle): Unit {}
fun caller(own source: Handle): Unit {
    val x = ((source))
    send(x, x, x)
}";
    with_source(text, |unit| {
        let body = unit.function("caller")?;
        let input = projected(unit, &body)?.input;
        let f = body.facts();
        let (errors, diagnostics) = replay(unit.snapshot.sources(), f, &input)?;
        let [first, last] = errors.as_slice() else {
            return Err("expected two errors from one call".into());
        };
        assert_eq!(first.statement, last.statement);
        assert_ne!(first.span, last.span);
        assert_eq!(first.prior_move, last.prior_move);
        assert_eq!(diagnostics, unit.observe()?.diagnostics());
        let render =
            |rows: &[LinearRejection]| render_all(unit.snapshot.sources(), f, &input, rows);
        let mut wrong = errors.clone();
        wrong.reverse();
        assert!(render(&wrong).is_err());
        wrong[1] = wrong[0];
        assert!(render(&wrong).is_err());
        let mut stale = errors.clone();
        stale[1].prior_move = Some(first.span);
        assert!(
            render(&stale).is_err(),
            "failed use cannot be a move origin"
        );
        let mut changed = input.clone();
        let Op::CallUnit { arguments, .. } =
            &mut changed.blocks[input.entry].statements[last.statement].op
        else {
            return Err("expected direct call".into());
        };
        arguments.swap(1, 2);
        assert!(render_all(unit.snapshot.sources(), f, &changed, &errors).is_err());
        Ok(())
    })
}
