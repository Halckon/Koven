//! Independently replay the actual registered source-qualified resource deinit.
use super::*;
use crate::ssa::model::{Function, Instruction, InstructionId, Module};
use lang_frontend::{
    parser::{Expression, Item, ParsedFile, Statement, StringPart},
    type_checking::{
        BuiltinType, ParameterMode, UnitAggregateProjectionReceiver, UnitCallTarget,
        UnitConstructionTarget, UnitExpressionId,
    },
};

pub(super) fn tail_source(
    view: &OwnedCompilationUnitView<'_, '_>,
    request: Request,
    parsed: &[&ParsedFile],
) -> Option<(Span, Span)> {
    let source = request.lexical_exit.source_unit();
    let file = parsed.get(source.index())?;
    let ast = file.ast();
    let Statement::Block { elements } = ast
        .statements()
        .get(request.lexical_exit.statement())
        .ok()?
        .payload()
    else {
        return None;
    };
    let [_, _, _, tail] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.statements().get(*tail).ok()?.payload() else {
        return None;
    };
    let call = ast.expressions().get(*expression).ok()?;
    let Expression::Call { arguments, .. } = call.payload() else {
        return None;
    };
    let [arg] = arguments.as_slice() else {
        return None;
    };
    let literal = ast.expressions().get(arg.value).ok()?;
    let Expression::String { parts } = literal.payload() else {
        return None;
    };
    let [StringPart::Text(text)] = parts.as_slice() else {
        return None;
    };
    let id = UnitExpressionId::new(source, *expression);
    let typed = view.types();
    let call_fact = typed.call(id)?;
    let string = typed.types().builtin(BuiltinType::String)?;
    let unit = typed.types().builtin(BuiltinType::Unit)?;
    let [mapping] = call_fact.arguments() else {
        return None;
    };
    (call.span().source_id() == file.source_id()
        && literal.span().source_id() == file.source_id()
        && text.source_id() == file.source_id()
        && view.sources().slice(*text).ok()? == "tail"
        && typed.expression_type(UnitExpressionId::new(source, arg.value)) == Some(string)
        && matches!(call_fact.target(), UnitCallTarget::External(_))
        && call_fact.receiver().is_none()
        && call_fact.return_type() == unit
        && (
            mapping.argument_index(),
            mapping.parameter_index(),
            mapping.mode(),
            mapping.parameter_type(),
        ) == (0, 0, ParameterMode::Borrow, string)
        && call_fact.prints_line()
        && !call_fact.aborts()
        && view.ownership().call_may_dispatch(id) == Some(true))
    .then_some((literal.span(), call.span()))
}

fn value(row: &Instruction) -> Option<ValueId> {
    match row.results.as_slice() {
        [EntityId::Value(v)] => Some(*v),
        _ => None,
    }
}

pub(super) fn replay_deinit(
    module: &Module,
    resource_type: SsaTypeId,
    view: &OwnedCompilationUnitView<'_, '_>,
    request: Request,
    parsed: &[&ParsedFile],
) -> Option<(FunctionId, InstructionId)> {
    replay_deinit_for_ctor(
        module,
        resource_type,
        view,
        request.resource_ctor,
        parsed,
        "drop ",
    )
}

/// Reuse the actual authored deinit body and physical output tape for either
/// returned or captured resource, including borrowed String fields.
pub(super) fn replay_deinit_for_ctor(
    module: &Module,
    resource_type: SsaTypeId,
    view: &OwnedCompilationUnitView<'_, '_>,
    constructor: UnitExpressionId,
    parsed: &[&ParsedFile],
    prefix: &str,
) -> Option<(FunctionId, InstructionId)> {
    let typed = view.types();
    let construction = typed.construction(constructor)?;
    let UnitConstructionTarget::Nominal(owner) = construction.target() else {
        return None;
    };
    let nominal = typed.signatures().declaration(owner)?.nominal()?;
    let descriptor = nominal.deinit()?;
    let [field] = nominal.fields() else {
        return None;
    };
    let source = descriptor.item().source_unit();
    if descriptor.owner() != owner
        || descriptor.receiver_type() != construction.result_type()
        || descriptor.receiver_mode() != ParameterMode::Borrow
        || descriptor.body().source_unit() != source
        || nominal.symbol().source_unit() != source
        || !nominal.type_parameters().is_empty()
    {
        return None;
    }
    let ast = parsed.get(source.index())?.ast();
    let item = ast.items().get(descriptor.item().item()).ok()?;
    let Item::Deinit { body, .. } = item.payload() else {
        return None;
    };
    if *body != descriptor.body().statement() {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
        return None;
    };
    let [statement] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.statements().get(*statement).ok()?.payload()
    else {
        return None;
    };
    let print = ast.expressions().get(*expression).ok()?;
    let Expression::Call { arguments, .. } = print.payload() else {
        return None;
    };
    let [arg] = arguments.as_slice() else {
        return None;
    };
    let string = ast.expressions().get(arg.value).ok()?;
    let Expression::String { parts } = string.payload() else {
        return None;
    };
    let [
        StringPart::Text(prefix_span),
        StringPart::Interpolation {
            expression: field_read,
            ..
        },
    ] = parts.as_slice()
    else {
        return None;
    };
    let read_id = UnitExpressionId::new(source, *field_read);
    let read_node = ast.expressions().get(*field_read).ok()?;
    let projection = typed.aggregate_projection(read_id)?;
    let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
        return None;
    };
    let print_id = UnitExpressionId::new(source, *expression);
    let call = typed.call(print_id)?;
    if receiver.source_unit() != source
        || !matches!(
            ast.expressions().get(receiver.expression()).ok()?.payload(),
            Expression::This
        )
        || projection.expression() != read_id
        || projection.field() != field.symbol()
        || projection.ty() != field.ty()
        || typed.expression_type(receiver) != Some(descriptor.receiver_type())
        || view.sources().slice(*prefix_span).ok()? != prefix
        || view.sources().slice(read_node.span()).ok()? != "this.n"
        || !call.prints_line()
        || call.aborts()
        || view.ownership().call_may_dispatch(print_id) != Some(true)
    {
        return None;
    }
    let id = module.deinit(resource_type)?;
    let actor = module.function(id)?;
    let origin = Origin::Source(item.span());
    let mut actual = module.functions.iter().filter(|f| f.origin == origin);
    if actual.next()?.id != id
        || actual.next().is_some()
        || !actor.return_types.is_empty()
        || actor.never_returns
    {
        return None;
    }
    let receiver_type = EntityType::Loan {
        kind: LoanKind::Shared,
        target: resource_type,
    };
    let [block] = actor.blocks.as_slice() else {
        return None;
    };
    let [EntityId::Loan(this)] = block.parameters.as_slice() else {
        return None;
    };
    if actor.receiver != Some(receiver_type)
        || actor.entity(EntityId::Loan(*this))?.ty != receiver_type
        || !matches!(&block.terminator.as_ref()?.kind,TerminatorKind::Return{values} if values.is_empty())
    {
        return None;
    }
    replay_output(
        actor,
        *this,
        read_node.span(),
        *prefix_span,
        string.span(),
        print.span(),
        (
            prefix.as_bytes(),
            typed.types().builtin(BuiltinType::String) == Some(field.ty()),
        ),
    )
    .map(|prefix| (id, prefix))
}

fn replay_output(
    actor: &Function,
    this: crate::ssa::model::LoanId,
    read_span: Span,
    prefix_span: Span,
    string_span: Span,
    print_span: Span,
    (prefix_bytes, string_field): (&[u8], bool),
) -> Option<InstructionId> {
    let [block] = actor.blocks.as_slice() else {
        return None;
    };
    let producer = |v| one(actor, |row| row.results.as_slice() == [EntityId::Value(v)]);
    let read = one(actor, |row| {
        row.origin == Origin::Source(read_span)
            && if string_field {
                row.operation
                    == Operation::SharedHeapFieldLoan {
                        base: this,
                        field: 0,
                    }
            } else {
                row.operation
                    == Operation::HeapFieldRead {
                        receiver: this,
                        field: 0,
                    }
            }
    })?;
    let mut middle = vec![read.id];
    let fragment = if string_field {
        let [EntityId::Loan(field)] = read.results.as_slice() else {
            return None;
        };
        EntityId::Loan(*field)
    } else {
        let scalar_value = value(read)?;
        let scalar = one(actor, |row| {
            row.origin == Origin::Source(read_span)
                && row.operation
                    == Operation::StringFromScalar {
                        scalar: scalar_value,
                    }
        })?;
        middle.push(scalar.id);
        EntityId::Value(value(scalar)?)
    };
    let last = one(actor, |row| {
        row.origin == Origin::Source(read_span)
            && matches!(row.operation,Operation::StringAppend{fragment:actual,..} if actual==fragment)
    })?;
    let Operation::StringAppend {
        owner: prefix_accumulator,
        ..
    } = last.operation
    else {
        return None;
    };
    let prefix = producer(prefix_accumulator)?;
    if prefix.origin != Origin::Source(prefix_span)
        || !matches!(&prefix.operation,Operation::StringLiteral{bytes,..} if bytes.as_slice()==prefix_bytes)
    {
        return None;
    }
    middle.push(last.id);
    let fragment_retire = one(actor, |row| match fragment {
        EntityId::Value(owner) => row.operation == Operation::Drop { owner },
        EntityId::Loan(loan) => row.operation == Operation::BorrowEnd { loan },
        EntityId::Place(_) => false,
    })?;
    middle.push(fragment_retire.id);
    let result = value(last)?;
    let root = one(actor, |row| {
        row.origin == Origin::Source(string_span)
            && row.operation == Operation::RootPlace { owner: result }
    })?;
    let [EntityId::Place(place)] = root.results.as_slice() else {
        return None;
    };
    let begin = one(actor, |row| {
        row.operation
            == Operation::BorrowBegin {
                place: *place,
                kind: LoanKind::Shared,
            }
    })?;
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        return None;
    };
    let print = one(actor, |row| {
        row.origin == Origin::Source(print_span)
            && row.operation == Operation::PrintString { value: *loan }
    })?;
    let end = one(actor, |row| {
        row.operation == Operation::BorrowEnd { loan: *loan }
    })?;
    let drop = one(actor, |row| {
        row.operation == Operation::Drop { owner: result }
    })?;
    let expected = std::iter::once(prefix.id)
        .chain(middle)
        .chain([root.id, begin.id, print.id, end.id, drop.id])
        .collect::<Vec<_>>();
    if block.instructions.as_slice() != expected {
        return None;
    }
    Some(prefix.id)
}

pub(super) fn mutate_deinit(
    program: &mut Program,
    evidence: &Evidence,
    entry: FunctionId,
    view: &OwnedCompilationUnitView<'_, '_>,
    request: Request,
) -> Result<(), LoweringError> {
    let missing = || LoweringError {
        kind: LoweringErrorKind::InvalidModel,
        span: None,
    };
    let id = evidence.deinit;
    let original = program
        .module(id.module())
        .and_then(|m| m.function(id))
        .ok_or_else(missing)?
        .clone();
    let actor = program
        .module_mut(id.module())
        .and_then(|m| m.function_mut(id))
        .ok_or_else(missing)?;
    let prefix = actor
        .instructions
        .get_mut(evidence.prefix.index())
        .ok_or_else(missing)?;
    let Operation::StringLiteral { bytes, .. } = &mut prefix.operation else {
        return Err(missing());
    };
    *bytes = b"wrong".to_vec();
    let ordinary = verify_program_for_lowering(program).map_err(|_| missing())?;
    if replay(&ordinary, entry, view, request).is_some() {
        return Err(missing());
    }
    drop(ordinary);
    *program
        .module_mut(id.module())
        .and_then(|m| m.function_mut(id))
        .ok_or_else(missing)? = original.clone();
    let actor = program
        .module_mut(id.module())
        .and_then(|m| m.function_mut(id))
        .ok_or_else(missing)?;
    let block = actor.blocks.first().ok_or_else(missing)?.id;
    let term = actor.blocks[block.index()]
        .terminator
        .take()
        .ok_or_else(missing)?;
    actor
        .append_instruction(
            block,
            Operation::PrintLiteral {
                bytes: b"unexpected\n".to_vec(),
            },
            Vec::new(),
            term.origin.clone(),
        )
        .map_err(|_| missing())?;
    actor.blocks[block.index()].terminator = Some(term);
    let ordinary = verify_program_for_lowering(program).map_err(|_| missing())?;
    if replay(&ordinary, entry, view, request).is_some() {
        return Err(missing());
    }
    drop(ordinary);
    *program
        .module_mut(id.module())
        .and_then(|m| m.function_mut(id))
        .ok_or_else(missing)? = original;
    Ok(())
}
