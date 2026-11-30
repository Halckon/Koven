//! Exact, private observation of a bounded lexical child descriptor.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    ownership_checking::{LoanKind, RangeUseFact, RangeUseSite},
    parser::{Expression, ParsedFile, Statement},
    source::Span,
};
use std::collections::HashMap;

type Binding = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;
type Use = RangeUseFact<UnitExpressionId, UnitLoanTarget>;

#[derive(Default)]
pub(super) struct Index<'a> {
    uses: HashMap<UnitExpressionId, Option<&'a Use>>,
    pub(super) shared: HashMap<(UnitExpressionId, UnitExpressionId), Option<&'a UnitLoanTarget>>,
    pub(super) symbols: HashMap<(SourceUnitId, Span), Option<UnitSymbolId>>,
    pub(super) loop_evidence: std::cell::OnceCell<super::loop_observers::Continuations>,
}

impl<'a> Index<'a> {
    pub(super) fn build(
        names: &ValidatedCompilationUnitNames,
        owned: &'a dyn UnitPreflightFacts,
    ) -> Self {
        let mut index = Self::default();
        for row in owned.borrow_results().range_uses() {
            index
                .uses
                .entry(row.expression())
                .and_modify(|v| *v = None)
                .or_insert(Some(row));
        }
        for loan in owned.loans() {
            let target = (loan.kind() == LoanKind::Shared).then_some(loan.target());
            index
                .shared
                .entry((loan.call(), loan.argument()))
                .and_modify(|v| *v = None)
                .or_insert(target);
        }
        for reference in names.names().references() {
            let target = match reference.target() {
                UnitReferenceTarget::Symbol(symbol) => Some(*symbol),
                _ => None,
            };
            index
                .symbols
                .entry((reference.source_unit(), reference.span()))
                .and_modify(|v| *v = None)
                .or_insert(target);
        }
        index
    }
}

pub(super) fn candidate(file: &ParsedFile, scope: StatementId) -> Option<ExpressionId> {
    let ast = file.ast();
    let Statement::Block { elements } = ast.statements().get(scope).ok()?.payload() else {
        return None;
    };
    let [_, control, _] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = ast.statements().get(*control).ok()?.payload()
    else {
        return None;
    };
    let Expression::If {
        then_branch,
        else_branch: Some(_),
        ..
    } = ast.expressions().get(*expression).ok()?.payload()
    else {
        return None;
    };
    let Statement::ControlBody { elements } = ast.statements().get(*then_branch).ok()?.payload()
    else {
        return None;
    };
    let [only] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression {
        expression: observer,
    } = ast.statements().get(*only).ok()?.payload()
    else {
        return None;
    };
    let Expression::Call { arguments, .. } = ast.expressions().get(*observer).ok()?.payload()
    else {
        return None;
    };
    let [arg] = arguments.as_slice() else {
        return None;
    };
    matches!(ast.expressions().get(arg.value).ok()?.payload(),
        Expression::Call { arguments, .. } if arguments.len() == 2)
    .then_some(*expression)
}

pub(super) struct Named<'a> {
    pub(super) binding: &'a Binding,
    pub(super) arm: StatementId,
}

pub(super) fn admitted(
    file: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    index: &Index<'_>,
    fact: &Binding,
    location: (StatementId, ExpressionId),
    named: Option<Named<'_>>,
) -> Option<ExpressionId> {
    let (scope, control) = location;
    if fact.storage() != BorrowBindingStorage::NewRangeDescriptor || fact.parent().is_some() {
        return None;
    }
    let UnitLoanTarget::Place(root) = fact.origin() else {
        return None;
    };
    if !root.is_root() {
        return None;
    }
    let ast = file.ast();
    let unit = fact.binding().source_unit();
    let id = |e| UnitExpressionId::new(unit, e);
    let expression = |statement| match ast.statements().get(statement).ok()?.payload() {
        Statement::Expression { expression } => Some(*expression),
        _ => None,
    };
    let Statement::Block { elements } = ast.statements().get(scope).ok()?.payload() else {
        return None;
    };
    let [binding, _, after] = elements.as_slice() else {
        return None;
    };
    if crate::ssa::borrow_result_support::local_if::binding_marker(file, *binding)
        != Some(fact.marker_span())
    {
        return None;
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(other),
        ..
    } = ast.expressions().get(control).ok()?.payload()
    else {
        return None;
    };
    if typed
        .expression_type(id(control))
        .and_then(|ty| typed.types().get(ty))
        != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        || typed
            .expression_type(id(*condition))
            .and_then(|ty| typed.types().get(ty))
            != Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
        || !matches!(
            ast.expressions().get(*condition).ok()?.payload(),
            Expression::Name
        )
    {
        return None;
    }
    let arm = |branch| {
        let Statement::ControlBody { elements } = ast.statements().get(branch).ok()?.payload()
        else {
            return None;
        };
        let [only] = elements.as_slice() else {
            return None;
        };
        expression(*only)
    };
    let then_read = if let Some(named) = &named {
        if named.arm != *then_branch {
            return None;
        }
        let Statement::ControlBody { elements } = ast.statements().get(named.arm).ok()?.payload()
        else {
            return None;
        };
        let [decl, read] = elements.as_slice() else {
            return None;
        };
        if crate::ssa::borrow_result_support::local_if::binding_marker(file, *decl)
            != Some(named.binding.marker_span())
        {
            return None;
        }
        expression(*read)?
    } else {
        arm(*then_branch)?
    };
    let else_read = arm(*other)?;
    let final_read = expression(*after)?;
    let typed_call = |e| {
        typed
            .call(id(e))
            .filter(|c| !c.aborts() && c.receiver().is_none())
    };
    let symbol = |e| {
        let node = ast.expressions().get(e).ok()?;
        matches!(node.payload(), Expression::Name).then_some(())?;
        index.symbols.get(&(unit, node.span())).copied().flatten()
    };
    let parent_argument = |e| (symbol(e) == Some(fact.binding())).then_some(());
    let qualified_loan =
        |call, arg| index.shared.get(&(call, arg)).copied().flatten() == Some(fact.origin());
    let observer = |e| {
        let call = typed_call(e)?;
        let UnitCallTarget::Declaration(target) = call.target() else {
            return None;
        };
        let [mapping] = call.arguments() else {
            return None;
        };
        let Expression::Call { arguments, .. } = ast.expressions().get(e).ok()?.payload() else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        (mapping.mode() == ParameterMode::Borrow
            && !mapping.crosses_thread()
            && arg.mode_marker.is_none()
            && arg.named_prefix.is_none()
            && call.result_source() == CallableResultSource::Owned
            && typed.types().get(call.return_type())
                == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
            && qualified_loan(id(e), id(arg.value)))
        .then_some((target, arg.value))
    };
    let (observe, observed) = observer(then_read)?;
    let child = if let Some(row) = named.as_ref().map(|row| row.binding) {
        if row.binding() == fact.binding()
            || row.binding().source_unit() != unit
            || row.initializer().source_unit() != unit
            || row.storage() != BorrowBindingStorage::NewRangeDescriptor
            || row.parent().is_some()
            || row.upstream_range_source().is_some()
            || row.origin() != fact.origin()
            || symbol(observed) != Some(row.binding())
        {
            return None;
        }
        row.initializer().expression()
    } else {
        observed
    };
    let (other_observe, other_parent) = observer(else_read)?;
    let (final_observe, final_parent) = observer(final_read)?;
    if observe != other_observe || observe != final_observe {
        return None;
    }
    parent_argument(other_parent)?;
    parent_argument(final_parent)?;
    let provider = |call: &UnitCallDescriptor| {
        let UnitCallTarget::Declaration(target) = call.target() else {
            return None;
        };
        let names = names.names().index();
        let decl = names.declarations().get(target.index())?;
        let package = names.packages().get(decl.package().index())?.name()?;
        (decl.name() == "take"
            && package.segments() == ["koven", "algorithms"]
            && decl.source_unit() != unit
            && matches!(call.result_source(), CallableResultSource::Carrier(_)))
        .then_some(decl.source_unit())
    };
    let parent_source = fact.source_loan()?;
    if parent_source.call() != fact.initializer()
        || !qualified_loan(parent_source.call(), parent_source.argument())
        || provider(typed_call(child)?)? != provider(typed.call(parent_source.call())?)?
    {
        return None;
    }
    let Expression::Call { arguments, .. } = ast.expressions().get(child).ok()?.payload() else {
        return None;
    };
    let [source, count] = arguments.as_slice() else {
        return None;
    };
    parent_argument(source.value)?;
    if source.mode_marker.is_some()
        || source.named_prefix.is_some()
        || count.mode_marker.is_some()
        || count.named_prefix.is_some()
        || !matches!(
            ast.expressions().get(count.value).ok()?.payload(),
            Expression::Literal(_)
        )
    {
        return None;
    }
    let source_loan = match named {
        Some(named) => named.binding.source_loan()?,
        None => {
            let row = index.uses.get(&id(child)).copied().flatten()?;
            if row.site() != RangeUseSite::Call(id(then_read))
                || row.origin() != fact.origin()
                || row.upstream_source_loan().is_some()
            {
                return None;
            }
            row.source_loan()
        }
    };
    (source_loan.call() == id(child)
        && source_loan.argument() == id(source.value)
        && source_loan != parent_source
        && qualified_loan(source_loan.call(), source_loan.argument()))
    .then_some(control)
}
