//! SPEC-1480：只在离线宿主构造直线整根调用的候选，不读取正式所有权产物。
use super::*;
use lang_frontend::{
    diagnostic::{Diagnostic as Structured, Severity, codes},
    name_resolution::UnitReferenceTarget,
};

// 内核只提供字节坐标。按本次调用点取回已选形参，不能复用首次移出所选的形参。
fn selected(
    f: &output_host::Source<'_>,
    input: &Input,
    error: &LinearRejection,
) -> Result<(Span, UnitSymbolId, Span), String> {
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
        return Err("expected a direct call rejection".into());
    };
    let ([arg], Some([mode])) = (
        arguments.as_slice(),
        input.callees.get(*callee).map(Vec::as_slice),
    ) else {
        return Err("expected one argument".into());
    };
    if mode.mode != Mode::Own
        || arg.local != error.local
        || arg.span != error.span
        || arg.receiver
        || arg.field.is_some()
        || arg.element.is_some()
        || arg.name.is_some()
    {
        return Err("expected a whole-root move".into());
    }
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
    let (UnitCallTarget::Declaration(id), [binding], [actual]) =
        (call.target(), call.arguments(), args)
    else {
        return Err("expected a unary declaration".into());
    };
    let formal = f
        .typed
        .signatures()
        .declaration(id)
        .and_then(|s| s.callable())
        .and_then(|s| s.parameters().get(binding.parameter_index()))
        .ok_or("missing formal")?;
    let operand = f.expression(actual.value)?.span();
    let symbol = f.named_symbol(actual.value)?;
    if bytes(operand) != error.span
        || binding.argument_index() != 0
        || binding.mode() != ParameterMode::Value
        || formal.mode() != binding.mode()
        || binding.parameter_type() != formal.ty()
        || f.typed.symbol_type(symbol) != Some(formal.ty())
    {
        return Err("different source operand or signature".into());
    }
    Ok((operand, symbol, formal.span()))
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
    let errors = linear_diagnostics(input).map_err(|e| format!("{e:?}"))?;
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
    for error in errors {
        if error.code != "MOVE_UNAVAILABLE"
            || error.conflict.is_some()
            || previous.is_some_and(|i| i >= error.statement)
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
        diagnostic
            .add_label(sources, formal, "selected parameter declared here")
            .map_err(host::message)?;
        result.push(diagnostic);
        previous = Some(error.statement);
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
