//! 只接纳 CB-02 的单层循环。跟随被选声明和符号，输出读取实际 println 及其插值字段。
use super::{
    Call, DeclarationId, ExpressionId, Program, Source, Span, StatementId, Unit, UnitSymbolId,
    deinit, host, main_output,
};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitDeclaration},
    parser::{
        AssignmentOperator, BinaryOperator, ClassifierKind, Expression, FunctionBody, FunctionForm,
        Item, LiteralKind, NameMarker, PrefixOperator, Statement, StringPart, VariableKind,
    },
    type_checking::{
        BuiltinType, ParameterMode, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitCallableTarget, UnitConstructionTarget, UnitDisplayTarget, UnitInterpolationPart,
        UnitStatementId,
    },
};
use lang_frontend_kernel::input::TypeClass;

fn declaration<'a>(f: &Source<'a>, id: DeclarationId) -> Result<&'a UnitDeclaration, String> {
    f.names
        .index()
        .declarations()
        .iter()
        .find(|d| d.id() == id && d.source_unit() == f.unit)
        .ok_or_else(|| "expected a same-source declaration".into())
}

fn selected(f: &Source<'_>, site: ExpressionId, mode: ParameterMode) -> Result<Call, String> {
    let (call, argument) = f.unary_call(site)?;
    let UnitCallTarget::Declaration(target) = call.target() else {
        return Err("expected a direct selected call".into());
    };
    let decl = declaration(f, target)?;
    let sig = f
        .typed
        .signatures()
        .declaration(target)
        .and_then(|s| s.callable())
        .ok_or("missing selected signature")?;
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        parameters,
        ..
    } = f.item(decl.root())?
    else {
        return Err("expected a function block".into());
    };
    let ([formal], [actual], [param]) = (sig.parameters(), call.arguments(), parameters.as_slice())
    else {
        return Err("expected a single parameter and argument".into());
    };
    let NameMarker::Present(name) = param.name else {
        return Err("missing parameter name".into());
    };
    let parameter = f.symbol_at(name, SymbolKind::ValueParameter)?;
    if sig.target() != UnitCallableTarget::Declaration(target)
        || sig.name_span() != decl.name_span()
        || sig.receiver().is_some()
        || !sig.type_parameters().is_empty()
        || sig.return_type() != call.return_type()
        || formal.span() != param.span
        || formal.symbol() != Some(parameter)
        || formal.mode() != mode
        || actual.mode() != mode
        || actual.parameter_type() != formal.ty()
        || f.typed.symbol_type(parameter) != Some(formal.ty())
    {
        return Err("different synchronous call binding".into());
    }
    Ok(Call {
        site: f.id(site),
        argument: f.id(argument),
        target,
        parameter,
        formal: formal.span(),
        ty: formal.ty(),
        body: *body,
    })
}

fn local(
    f: &Source<'_>,
    id: StatementId,
    want: VariableKind,
) -> Result<(UnitSymbolId, ExpressionId), String> {
    let Statement::LocalVariable { declaration } = *f.statement(id)?.payload() else {
        return Err("expected local declaration".into());
    };
    let Item::Variable {
        name: NameMarker::Present(name),
        kind,
        initializer,
        ..
    } = *f.item(declaration)?
    else {
        return Err("expected named local".into());
    };
    let symbol = f.symbol_at(name, SymbolKind::Variable)?;
    if kind != want || f.typed.symbol_type(symbol) != f.typed.expression_type(f.id(initializer)) {
        return Err("different local binding".into());
    }
    Ok((symbol, initializer))
}

fn binary(
    f: &Source<'_>,
    id: ExpressionId,
    op: BinaryOperator,
    root: UnitSymbolId,
) -> Result<ExpressionId, String> {
    if let Expression::Binary {
        left,
        operator,
        right,
        ..
    } = *f.expression(id)?.payload()
        && operator == op
        && f.named_symbol(left)? == root
    {
        return Ok(right);
    }
    Err("different counter or comparison".into())
}

fn assignment(
    f: &Source<'_>,
    id: StatementId,
    symbol: UnitSymbolId,
) -> Result<ExpressionId, String> {
    let site = f.expr_statement(id)?;
    let fact = f.typed.assignment(f.id(site)).ok_or("missing assignment")?;
    if let Expression::Assignment {
        target,
        operator: AssignmentOperator::Assign,
        value,
        ..
    } = *f.expression(site)?.payload()
        && f.named_symbol(target)? == symbol
        && fact.target() == f.id(target)
        && fact.value() == f.id(value)
        && fact.falls_through()
    {
        return Ok(value);
    }
    Err("different control assignment".into())
}

fn control<'a>(f: &Source<'a>, branch: StatementId) -> Result<&'a [StatementId], String> {
    let Statement::ControlBody { elements } = f.statement(branch)?.payload() else {
        return Err("expected a braced arm".into());
    };
    Ok(elements)
}

fn only(ids: &[StatementId]) -> Result<StatementId, String> {
    let [id] = ids else {
        return Err("expected a single statement".into());
    };
    Ok(*id)
}

// 普通文本或一个 Int 字段的插值。析构必须读 this，观察函数必须读所选形参。
fn print(
    f: &Source<'_>,
    statement: StatementId,
    projection: Option<(UnitSymbolId, Option<UnitSymbolId>)>,
) -> Result<Span, String> {
    let operand = f.print_operand(f.expr_statement(statement)?)?;
    let Expression::String { parts } = f.expression(operand)?.payload() else {
        return Err("expected string output".into());
    };
    let Some((field, root)) = projection else {
        let [StringPart::Text(span)] = parts.as_slice() else {
            return Err("expected plain output".into());
        };
        return Ok(*span);
    };
    let Some(
        [
            UnitInterpolationPart::Text(span),
            UnitInterpolationPart::Format {
                operand,
                target: UnitDisplayTarget::Builtin(BuiltinType::Int),
            },
        ],
    ) = f.typed.interpolation_plan(f.id(operand))
    else {
        return Err("expected a single Int interpolation".into());
    };
    let Expression::Member {
        receiver,
        safe: false,
        ..
    } = *f.expression(operand.expression())?.payload()
    else {
        return Err("expected a direct field read".into());
    };
    let selected = f
        .typed
        .aggregate_projection(*operand)
        .ok_or("missing field projection")?;
    let correct = match root {
        Some(symbol) => f.named_symbol(receiver)? == symbol,
        None => matches!(f.expression(receiver)?.payload(), Expression::This),
    };
    if !correct
        || selected.field() != field
        || selected.receiver() != UnitAggregateProjectionReceiver::Expression(f.id(receiver))
    {
        return Err("different generation field".into());
    }
    Ok(*span)
}

fn resource(
    f: &Source<'_>,
    root: UnitSymbolId,
    init: ExpressionId,
    counter: UnitSymbolId,
) -> Result<(UnitSymbolId, Span), String> {
    let value = f.direct_operand(init)?;
    let ctor = f
        .typed
        .construction(f.id(init))
        .ok_or("missing construction")?;
    let UnitConstructionTarget::Nominal(target) = ctor.target() else {
        return Err("expected a nominal resource".into());
    };
    let Item::Classifier(class) = f.item(declaration(f, target)?.root())? else {
        return Err("missing resource class".into());
    };
    let nominal = f
        .typed
        .signatures()
        .declaration(target)
        .and_then(|s| s.nominal())
        .ok_or("missing class signature")?;
    let ([field], [arg]) = (nominal.fields(), ctor.arguments()) else {
        return Err("expected one stored field".into());
    };
    if !matches!(class.kind, ClassifierKind::Class { .. })
        || !class.type_parameters.is_empty()
        || !class.supertypes.is_empty()
        || !class.primary_constructor.as_ref().is_some_and(
            |ctor| matches!(ctor.fields.as_slice(), [x] if x.kind == VariableKind::Val),
        )
        || field.ty() != f.builtin(BuiltinType::Int)?
        || f.named_symbol(value)? != counter
        || arg.parameter_symbol() != Some(field.symbol())
        || arg.argument() != f.id(value)
        || arg.parameter_index() != 0
        || arg.evaluation_index() != 0
        || arg.parameter_type() != field.ty()
        || f.typed.symbol_type(root) != Some(ctor.result_type())
        || host::type_class(f.typed, ctor.result_type())? != TypeClass::LexicalResource
    {
        return Err("expected construction from the current counter".into());
    }
    let [member] = class
        .body
        .as_ref()
        .ok_or("missing class body")?
        .members
        .as_slice()
    else {
        return Err("expected only deinit".into());
    };
    let body = deinit::body(f, *member, nominal.deinit())?;
    Ok((
        field.symbol(),
        print(f, only(body)?, Some((field.symbol(), None)))?,
    ))
}

fn callback(f: &Source<'_>, invoke: Call) -> Result<(ExpressionId, Call), String> {
    let (_, indirect) = local(f, only(f.block(invoke.body)?)?, VariableKind::Val)?;
    let Expression::Call {
        callee, arguments, ..
    } = f.expression(indirect)?.payload()
    else {
        return Err("expected an invocation".into());
    };
    let called = f
        .typed
        .call(f.id(indirect))
        .ok_or("missing indirect call")?;
    if !arguments.is_empty()
        || f.named_symbol(*callee)? != invoke.parameter
        || called.target() != UnitCallTarget::FunctionValue
        || called.aborts()
        || called.return_type() != f.builtin(BuiltinType::Unit)?
    {
        return Err("expected the selected callback parameter".into());
    }
    let Expression::Lambda {
        move_span: None,
        parameters,
        body,
        ..
    } = f.expression(invoke.argument.expression())?.payload()
    else {
        return Err("expected a shared callback".into());
    };
    let Statement::LambdaBody { elements } = f.statement(*body)?.payload() else {
        return Err("missing lambda body".into());
    };
    if !parameters.is_empty() {
        return Err("expected a zero-argument callback".into());
    }
    let read = selected(f, f.expr_statement(only(elements)?)?, ParameterMode::Borrow)?;
    Ok((indirect, read))
}

pub(super) fn read<'a>(unit: &'a Unit<'_>) -> Result<Program<'a>, String> {
    let f = unit.function("main")?.facts();
    let sources = unit.snapshot.sources();

    let number = |id| -> Result<usize, String> {
        let node = f.expression(id)?;
        if !matches!(node.payload(), Expression::Literal(LiteralKind::Integer(_)))
            || f.typed.expression_type(f.id(id)) != Some(f.builtin(BuiltinType::Int)?)
        {
            return Err("expected an Int literal".into());
        }
        sources
            .slice(node.span())
            .map_err(host::message)?
            .parse()
            .map_err(host::message)
    };
    let label = |span| -> Result<&str, String> {
        let text = sources.slice(span).map_err(host::message)?;
        if text.contains('\\') {
            return Err("escaped output outside CB-02".into());
        }
        Ok(text)
    };
    let plain = |id| label(print(f, id, None)?);
    let [first, separator, second] = f.block(main_output::main_body(f)?)? else {
        return Err("expected two calls separated by output".into());
    };
    let run = |id| -> Result<_, String> {
        let call = selected(f, f.expr_statement(id)?, ParameterMode::Borrow)?;
        Ok((call, number(call.argument.expression())?))
    };
    let runs = [run(*first)?, run(*second)?];
    let caller = runs[0].0;
    if caller.target != runs[1].0.target {
        return Err("different loop functions".into());
    }
    let [start, flag, loop_id] = f.block(caller.body)? else {
        return Err("expected a single loop after two controls".into());
    };
    let (counter, zero) = local(f, *start, VariableKind::Var)?;
    let (transfer, initial) = local(f, *flag, VariableKind::Var)?;
    let Expression::Literal(LiteralKind::Boolean(mut first_own)) =
        *f.expression(initial)?.payload()
    else {
        return Err("missing initial branch".into());
    };
    let Statement::While {
        condition, body, ..
    } = *f.statement(*loop_id)?.payload()
    else {
        return Err("missing while loop".into());
    };
    let limit = number(binary(f, condition, BinaryOperator::Less, counter)?)?;
    if number(zero)? != 0
        || limit > 4
        || f.typed
            .loop_falls_through(UnitStatementId::new(f.unit, *loop_id))
            != Some(true)
    {
        return Err("expected a bounded loop starting at zero".into());
    }
    let [create, choose, toggle, advance, a, b] = f.block(body)? else {
        return Err("unexpected loop effects".into());
    };
    let (root, init) = local(f, *create, VariableKind::Val)?;
    let (field, drop_prefix) = resource(f, root, init, counter)?;
    let split = f.expr_statement(*choose)?;
    let Expression::If {
        condition: guard,
        then_branch,
        else_branch: Some(other),
        ..
    } = *f.expression(split)?.payload()
    else {
        return Err("missing conditional handoff".into());
    };
    let negated = |id| {
        matches!(f.expression(id).map(|n| n.payload()),
            Ok(Expression::Prefix { operator: PrefixOperator::Not, operand, .. })
                if f.named_symbol(*operand) == Ok(transfer))
    };
    if negated(guard) {
        first_own = !first_own;
    } else if f.named_symbol(guard)? != transfer {
        return Err("different handoff condition".into());
    }
    let take = selected(
        f,
        f.expr_statement(only(control(f, then_branch)?)?)?,
        ParameterMode::Value,
    )?;
    let (_, pass) = local(f, only(control(f, other)?)?, VariableKind::Val)?;
    let invoke = selected(f, pass, ParameterMode::Borrow)?;
    let (indirect, read) = callback(f, invoke)?;
    if f.named_symbol(take.argument.expression())? != root
        || f.named_symbol(read.argument.expression())? != root
        || take.ty != read.ty
    {
        return Err("handoff and capture must use this iteration's root".into());
    }
    let increment = assignment(f, *advance, counter)?;
    if !negated(assignment(f, *toggle, transfer)?)
        || number(binary(f, increment, BinaryOperator::Add, counter)?)? != 1
    {
        return Err("expected a toggle and a unit increment".into());
    }
    let tail_first = !matches!(
        f.expression(f.expr_statement(*a)?)?.payload(),
        Expression::If { .. }
    );
    let (test, tail) = if tail_first { (*b, *a) } else { (*a, *b) };
    let Expression::If {
        condition: test,
        then_branch,
        else_branch: None,
        ..
    } = *f.expression(f.expr_statement(test)?)?.payload()
    else {
        return Err("expected the guarded continue".into());
    };
    let [mark, jump] = control(f, then_branch)? else {
        return Err("expected output before continue".into());
    };
    let jump = f.expr_statement(*jump)?;
    if f.named_symbol(binary(f, test, BinaryOperator::Equal, counter)?)? != caller.parameter
        || !matches!(f.expression(jump)?.payload(), Expression::Continue { .. })
        || f.typed.expression_falls_through(f.id(jump)) != Some(false)
    {
        return Err("expected a continue on the updated counter".into());
    }
    Ok(Program {
        f,
        source_len: sources
            .source_text(f.ast.source_id())
            .map_err(host::message)?
            .len(),
        runs,
        root,
        init: f.id(init),
        split: f.id(split),
        scope: f.statement(body)?.span(),
        header: f.expression(condition)?.span(),
        jump_test: f.expression(test)?.span(),
        jump: f.id(jump),
        limit,
        first_own,
        tail_first,
        take,
        invoke,
        indirect: f.id(indirect),
        read,
        transfer: plain(only(f.block(take.body)?)?)?,
        callback: label(print(
            f,
            only(f.block(read.body)?)?,
            Some((field, Some(read.parameter))),
        )?)?,
        drop_prefix: label(drop_prefix)?,
        jump_line: plain(*mark)?,
        tail: plain(tail)?,
        separator: plain(*separator)?,
    })
}
