//! A direct scalar read across one lexical conditional while its receiver loan
//! remains live. This is a preflight control certificate, not a lowering route.
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{UnitReferenceTarget, UnitSymbolId, ValidatedCompilationUnitNames},
    ownership_checking::{
        BorrowBindingFact, BorrowBindingStorage, LoanKind, UnitDropFact, UnitDropPoint,
        UnitDropTarget, UnitLoanTarget, UnitPreflightFacts,
    },
    parser::{
        BinaryOperator, Expression, FunctionBody, FunctionForm, Item, LiteralKind, NameMarker,
        ParsedFile, Statement, StringPart, VariableKind,
    },
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CallableResultSource, CompilationUnitTypes, Copyability,
        ParameterMode, UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId,
    },
};

pub(super) fn admitted(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    drop_facts: &[UnitDropFact],
) -> Option<[ExpressionId; 2]> {
    let unit = fact.binding().source_unit();
    let id = |expression| UnitExpressionId::new(unit, expression);
    let source = names.names().source_units().get(unit.index())?;
    if source.source_unit() != unit
        || names
            .names()
            .index()
            .source_units()
            .get(unit.index())?
            .source_id()
            != file.source_id()
        || fact.marker_span().source_id() != file.source_id()
    {
        return None;
    }
    let int = typed.types().builtin(BuiltinType::Int)?;
    let boolean = typed.types().builtin(BuiltinType::Boolean)?;
    let unit_type = typed.types().builtin(BuiltinType::Unit)?;
    let loan = fact.source_loan()?;
    let UnitLoanTarget::Place(place) = fact.origin() else {
        return None;
    };
    let root = place.root();
    if !place.is_root()
        || root.source_unit() != unit
        || root == fact.binding()
        || fact.storage() != BorrowBindingStorage::BorrowedStorage
        || fact.parent().is_some()
        || loan.call() != fact.initializer()
        || loan.call().source_unit() != unit
        || loan.argument().source_unit() != unit
        || typed.symbol_type(fact.binding()) != Some(int)
        || typed.copyability(int) != Copyability::Copyable
        || !owned.formed_owned_locals().contains(&root)
    {
        return None;
    }
    let ast = file.ast();
    let expressions = ast.expressions();
    let symbol_span = |symbol: UnitSymbolId| {
        source
            .resolution()
            .symbols()
            .iter()
            .find(|row| row.id() == symbol.symbol())
            .map(|row| row.span())
    };
    let reference = |expression, symbol| {
        let Ok(node) = expressions.get(expression) else {
            return false;
        };
        matches!(node.payload(), Expression::Name)
            && matches!(names.names().references_at(unit, node.span()), [row]
                if row.source_unit() == unit && row.span() == node.span()
                    && row.target() == &UnitReferenceTarget::Symbol(symbol))
    };
    let getter = typed.call(loan.call())?;
    let receiver = getter.receiver()?;
    if !matches!(getter.target(), UnitCallTarget::Symbol(_))
        || getter.expression() != loan.call()
        || getter.aborts()
        || getter.return_type() != int
        || getter.borrow_return()?.origin() != BorrowReturnOrigin::Receiver
        || !getter.arguments().is_empty()
        || receiver.origin() != UnitCallReceiverOrigin::Expression(loan.argument())
        || receiver.mode() != ParameterMode::Borrow
        || receiver.is_qualified_super()
        || typed.symbol_type(root) != Some(receiver.ty())
        || typed.copyability(receiver.ty()) != Copyability::MoveOnly
        || typed.expression_type(loan.argument()) != Some(receiver.ty())
        || !reference(loan.argument().expression(), root)
    {
        return None;
    }
    let mut matching_loans = owned
        .loans()
        .iter()
        .filter(|row| row.call() == loan.call() && row.argument() == loan.argument());
    let row = matching_loans.next()?;
    if matching_loans.next().is_some()
        || row.kind() != LoanKind::Shared
        || row.target() != fact.origin()
        || row.begin_span() != expressions.get(loan.argument().expression()).ok()?.span()
        || row.end_span() != expressions.get(loan.call().expression()).ok()?.span()
    {
        return None;
    }

    // The actual lexical end names precisely the function block, not a
    // syntactically guessed point after the comparison.
    let mut ends = owned
        .borrow_results()
        .ends()
        .iter()
        .filter(|end| end.binding() == fact.binding());
    let UnitDropPoint::AfterStatement(end) = ends.next()?.point() else {
        return None;
    };
    if ends.next().is_some() || end.source_unit() != unit {
        return None;
    }
    let block = end.statement();
    let mut functions = ast.items().iter().filter(|(_, node)| {
        matches!(
            node.payload(),
            Item::Function {
                form: FunctionForm::Explicit { body: FunctionBody::Block(body), .. },
                ..
            } if *body == block
        )
    });
    functions.next()?;
    if functions.next().is_some() {
        return None;
    }
    let Statement::Block { elements } = ast.statements().get(block).ok()?.payload() else {
        return None;
    };
    let [owner_statement, binding_statement, control_statement] = elements.as_slice() else {
        return None;
    };
    let variable = |statement: StatementId| {
        let Statement::LocalVariable { declaration } =
            ast.statements().get(statement).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        Some((*kind, *name, *initializer))
    };
    let (owner_kind, owner_name, owner_initializer) = variable(*owner_statement)?;
    let (binding_kind, binding_name, binding_initializer) = variable(*binding_statement)?;
    if owner_kind != VariableKind::Val
        || symbol_span(root) != Some(owner_name)
        || typed.expression_type(id(owner_initializer)) != Some(receiver.ty())
        || typed.expression_falls_through(id(owner_initializer)) != Some(true)
        || binding_kind != VariableKind::BorrowVal(fact.marker_span())
        || symbol_span(fact.binding()) != Some(binding_name)
        || id(binding_initializer) != fact.initializer()
        || typed.expression_falls_through(id(binding_initializer)) != Some(true)
    {
        return None;
    }
    let mut drops = drop_facts
        .iter()
        .filter(|row| row.target() == UnitDropTarget::Named(root));
    let drop = drops.next()?;
    if drops.next().is_some()
        || drop.point() != UnitDropPoint::AfterStatement(end)
        || drop.value_origin() != owner_name
        || drop.is_conditional_temporary()
    {
        return None;
    }
    let Statement::Expression {
        expression: control,
    } = ast.statements().get(*control_statement).ok()?.payload()
    else {
        return None;
    };
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(else_branch),
        ..
    } = expressions.get(*control).ok()?.payload()
    else {
        return None;
    };
    let Expression::Binary {
        operator: BinaryOperator::Equal,
        left,
        right,
        ..
    } = expressions.get(*condition).ok()?.payload()
    else {
        return None;
    };
    if !reference(*left, fact.binding())
        || typed.expression_type(id(*left)) != Some(int)
        || typed.expression_type(id(*right)) != Some(int)
        || !matches!(
            expressions.get(*right).ok()?.payload(),
            Expression::Literal(LiteralKind::Integer(_))
        )
        || typed.expression_type(id(*condition)) != Some(boolean)
        || typed.expression_falls_through(id(*condition)) != Some(true)
        || typed.expression_falls_through(id(*control)) != Some(true)
    {
        return None;
    }
    // Both authored arms are one direct normal output of an independent
    // literal; neither can use, transfer, replace or alias the live owner.
    for arm in [*then_branch, *else_branch] {
        let Statement::ControlBody { elements } = ast.statements().get(arm).ok()?.payload() else {
            return None;
        };
        let [statement] = elements.as_slice() else {
            return None;
        };
        let Statement::Expression { expression } = ast.statements().get(*statement).ok()?.payload()
        else {
            return None;
        };
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = expressions.get(*expression).ok()?.payload()
        else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let Expression::String { parts } = expressions.get(argument.value).ok()?.payload() else {
            return None;
        };
        let call = typed.call(id(*expression))?;
        if !call.prints_line()
            || call.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || call.return_type() != unit_type
            || argument.mode_marker.is_some()
            || argument.named_prefix.is_some()
            || !type_arguments.is_empty()
            || !parts.iter().all(|part| matches!(part, StringPart::Text(_)))
            || typed.expression_falls_through(id(*expression)) != Some(true)
            || typed.expression_falls_through(id(argument.value)) != Some(true)
        {
            return None;
        }
    }
    Some([*condition, *control])
}
