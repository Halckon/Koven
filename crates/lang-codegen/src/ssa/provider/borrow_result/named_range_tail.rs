//! Terminal scalar consumption of one authorized Range borrowing a named ordinary result.
use super::*;
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{LoanKind, RangeUseSite},
    parser::LiteralKind,
    type_checking::BuiltinType,
};

pub(super) fn admitted(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    binding: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
) -> Option<ExpressionId> {
    let unit = binding.binding().source_unit();
    let id = |id| UnitExpressionId::new(unit, id);
    let storage = binding.source_loan()?;
    let UnitLoanTarget::Place(place) = binding.origin() else {
        return None;
    };
    if !place.is_root()
        || binding.storage() != BorrowBindingStorage::BorrowedStorage
        || binding.parent().is_some()
        || storage.call() != binding.initializer()
        || storage.argument().source_unit() != unit
        || !owned.formed_owned_locals().contains(&place.root())
    {
        return None;
    }
    let expressions = file.ast().expressions();
    let reference = |expression, symbol| {
        expressions.get(expression).is_ok_and(|node| {
            matches!(node.payload(), Expression::Name)
                && names.names().references().iter().any(|r| {
                    r.source_unit() == unit
                        && r.span() == node.span()
                        && r.target() == &UnitReferenceTarget::Symbol(symbol)
                })
        })
    };
    let shared_loan = |call, argument| {
        owned.loans().iter().any(|loan| {
            loan.call() == call
                && loan.argument() == argument
                && loan.kind() == LoanKind::Shared
                && loan.target() == binding.origin()
        })
    };
    let producer = typed.call(storage.call())?;
    if !matches!(producer.target(), UnitCallTarget::Declaration(_))
        || producer.receiver().is_some()
        || producer.aborts()
        || producer.arguments().len() != 1
        || producer.borrow_return()?.origin() != BorrowReturnOrigin::Parameter(0)
        || !reference(storage.argument().expression(), place.root())
        || !shared_loan(storage.call(), storage.argument())
    {
        return None;
    }
    let statements = file.ast().statements();
    let tail = file.ast().items().iter().find_map(|(_, node)| {
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = node.payload()
        else {
            return None;
        };
        let Statement::Block { elements } = statements.get(*body).ok()?.payload() else {
            return None;
        };
        let [_, borrow, tail] = elements.as_slice() else {
            return None;
        };
        (local_if::binding_marker(file, *borrow) == Some(binding.marker_span())).then_some(*tail)
    })?;
    let Statement::Expression { expression: tail } = statements.get(tail).ok()?.payload() else {
        return None;
    };
    let Expression::Return {
        value: Some(call), ..
    } = expressions.get(*tail).ok()?.payload()
    else {
        return None;
    };
    let CallableResultSource::Owned = typed.call(id(*call))?.result_source() else {
        return None;
    };
    let consumer = typed.call(id(*call))?;
    let int = |ty| {
        matches!(
            typed.types().get(ty),
            Some(UnitTypeKind::Builtin(BuiltinType::Int))
        )
    };
    if !int(consumer.return_type())
        || consumer.receiver().is_some()
        || consumer.aborts()
        || !matches!(consumer.target(), UnitCallTarget::Declaration(_))
    {
        return None;
    }
    let Expression::Call { arguments, .. } = expressions.get(*call).ok()?.payload() else {
        return None;
    };
    let [view, trailing] = arguments.as_slice() else {
        return None;
    };
    let literal = |e| {
        matches!(
            expressions.get(e).ok().map(|node| node.payload()),
            Some(Expression::Literal(LiteralKind::Integer(_)))
        ) && typed.expression_type(id(e)).is_some_and(int)
    };
    if !literal(trailing.value)
        || consumer.arguments().len() != arguments.len()
        || consumer.arguments().iter().any(|argument| {
            argument.crosses_thread()
                || if argument.argument_index() == 0 {
                    argument.mode() != ParameterMode::Borrow
                } else {
                    !int(argument.parameter_type()) || argument.mode() == ParameterMode::Inout
                }
        })
    {
        return None;
    }
    let range_id = id(view.value);
    let range = typed.call(range_id)?;
    if !matches!(range.target(), UnitCallTarget::External(_))
        || !matches!(range.result_source(), CallableResultSource::Carrier(_))
    {
        return None;
    }
    let range = range.range_construction()?;
    let source = range.source();
    let Some(UnitTypeKind::Intrinsic {
        constructor: IntrinsicTypeConstructor::List,
        arguments,
    }) = typed
        .expression_type(source)
        .and_then(|ty| typed.types().get(ty))
    else {
        return None;
    };
    if !matches!(arguments.as_slice(), [element] if int(*element))
        || !reference(source.expression(), binding.binding())
        || !literal(range.begin().expression())
        || !literal(range.end().expression())
        || !shared_loan(range_id, source)
    {
        return None;
    }
    let facts = owned.borrow_results();
    let mut found = facts
        .range_uses()
        .iter()
        .filter(|fact| fact.expression() == range_id);
    let use_fact = found.next()?;
    if found.next().is_some()
        || use_fact.source_loan().call() != range_id
        || use_fact.source_loan().argument() != source
        || use_fact.site() != RangeUseSite::Call(id(*call))
        || use_fact.origin() != binding.origin()
        || !shared_loan(id(*call), range_id)
    {
        return None;
    }
    let mut ends = facts
        .ends()
        .iter()
        .filter(|end| end.binding() == binding.binding());
    (ends.next()?.point() == UnitDropPoint::ControlTransfer(id(*tail)) && ends.next().is_none())
        .then_some(*tail)
}
