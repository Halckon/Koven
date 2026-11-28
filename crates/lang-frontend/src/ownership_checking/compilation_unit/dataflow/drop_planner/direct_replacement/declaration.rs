//! Exact declarations for a direct Shared replacement, not dynamic loan identity.
use super::Watch;
use crate::{
    name_resolution::DeclarationId,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureDescriptor,
        UnitClosureCaptureSource, UnitLoanFact,
        compilation_unit::dataflow::{
            Checker,
            rotation_candidate::declaration::{Callable, checked_borrow_reader, normal_call},
        },
    },
    parser::{AssignmentOperator, Expression, FunctionForm, Item, Statement, VariableKind},
    type_checking::{
        BuiltinType, ParameterMode, UnitCallDescriptor, UnitCallTarget, UnitExpressionId,
        UnitStatementId, UnitTypeKind,
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DirectShared {
    pub(super) owner: DeclarationId,
    pub(super) callables: [Callable; 2],
    pub(super) captures: [UnitClosureCaptureDescriptor; 2],
    pub(super) reader: [(UnitCallDescriptor, UnitLoanFact); 2],
    // A normally returning fresh source on every taken delivery. Incoming
    // Current and Fresh must be matched by real backend slots, never this ID.
    pub(super) assignment: UnitExpressionId,
    pub(super) rhs: UnitExpressionId,
    pub(super) terminal: UnitExpressionId,
}

impl DirectShared {
    pub(super) fn collect(checker: &Checker<'_>, watch: &Watch) -> Option<Self> {
        let source = checker.source_unit;
        let ast = checker.parsed.ast();
        let expr = |id| ast.expressions().get(id).ok().map(|n| n.payload());
        let stmt = |id| ast.statements().get(id).ok().map(|n| n.payload());
        let unit = |id| UnitExpressionId::new(source, id);
        let block = |id| match stmt(id)? {
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                Some(elements.as_slice())
            }
            _ => None,
        };
        let binding = |id, kind| {
            let Statement::LocalVariable { declaration } = stmt(id)? else {
                return None;
            };
            let Item::Variable {
                name,
                kind: actual,
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            (*actual == kind).then_some((*checker.marker_symbol(*name)?, unit(*initializer)))
        };
        let Item::Function {
            form: FunctionForm::ImplicitUnitBlock(scope),
            parameters,
            extension_receiver: None,
            type_parameters,
            ..
        } = ast.items().get(watch.site.item()).ok()?.payload()
        else {
            return None;
        };
        let outer = watch.outer;
        let (xs, ys, provider) = match (parameters.as_slice(), outer) {
            ([xs, ys, provider], None) => (xs, ys, provider),
            ([xs, ys, flag, provider], Some(outer))
                if checker.marker_symbol(flag.name).copied() == Some(outer.flag) =>
            {
                (xs, ys, provider)
            }
            _ => return None,
        };
        let [first, loop_at, tail] = block(*scope)? else {
            return None;
        };
        let authorized_middle = watch.provider.statement();
        let authorized_middle = outer.map_or(authorized_middle, |outer| outer.statement);
        if !type_parameters.is_empty()
            || *loop_at != authorized_middle
            || *tail != watch.tail
            || binding(*first, VariableKind::Var)? != (watch.holder, watch.formations[0])
            || binding(*tail, VariableKind::Val)?.1 != watch.terminal
            || [xs, ys].map(|p| checker.marker_symbol(p.name).copied()) != watch.roots.map(Some)
        {
            return None;
        }
        let Statement::For {
            source: operand,
            body,
            ..
        } = stmt(watch.provider.statement())?
        else {
            return None;
        };
        let update = match (block(*body)?, watch.completion) {
            ([update], super::Completion::Fallthrough) => *update,
            ([update, jump], super::Completion::Continue(expected)) => {
                let Statement::Expression { expression } = stmt(*jump)? else {
                    return None;
                };
                if unit(*expression) != expected
                    || !matches!(expr(*expression)?, Expression::Continue { .. })
                    || watch.outer.is_some()
                {
                    return None;
                }
                *update
            }
            ([update, jump], super::Completion::Break(expected)) => {
                let Statement::Expression { expression } = stmt(*jump)? else {
                    return None;
                };
                if unit(*expression) != expected
                    || !matches!(expr(*expression)?, Expression::Break { .. })
                    || watch.outer.is_some()
                {
                    return None;
                }
                *update
            }
            _ => return None,
        };
        let Statement::Expression { expression: assign } = stmt(update)? else {
            return None;
        };
        let operand = ast.expressions().get(*operand).ok()?;
        if unit(*assign) != watch.assignment
            || !matches!(operand.payload(), Expression::Name)
            || checker.reference_symbol(operand.span())
                != checker.marker_symbol(provider.name).copied()
        {
            return None;
        }
        let assignment = checker.typed.assignment(watch.assignment)?;
        let rhs = assignment.value();
        let Expression::Group { expression: leaf } = expr(rhs.expression())? else {
            return None;
        };
        if rhs.source_unit() != source
            || unit(*leaf) != watch.formations[1]
            || assignment.operator() != AssignmentOperator::Assign
            || !assignment.falls_through()
        {
            return None;
        }
        let mut owners = checker
            .names
            .index()
            .declarations()
            .iter()
            .filter(|row| row.source_unit() == source && row.root() == watch.site.item());
        let owner = owners.next()?.id();
        if owners.next().is_some() {
            return None;
        }
        let signature = checker.typed.signatures().declaration(owner)?.callable()?;
        let (x, y, flags) = match (signature.parameters(), outer) {
            ([x, y, flags], None) => (x, y, flags),
            ([x, y, flag, flags], Some(outer))
                if flag.mode() == ParameterMode::Borrow
                    && checker.typed.types().get(flag.ty())
                        == Some(&UnitTypeKind::Builtin(BuiltinType::Boolean))
                    && checker.typed.symbol_type(outer.flag) == Some(flag.ty()) =>
            {
                (x, y, flags)
            }
            _ => return None,
        };
        if x.mode() != ParameterMode::Value
            || y.mode() != ParameterMode::Value
            || flags.mode() != ParameterMode::Borrow
        {
            return None;
        }
        let check = |side: usize| {
            let id = watch.formations[side];
            let mut rows = checker.closures.iter().filter(|row| row.expression() == id);
            let descriptor = *rows.next()?;
            if rows.next().is_some()
                || descriptor.move_owned()
                || !checker.visited_lambdas.contains(&id)
            {
                return None;
            }
            let Expression::Lambda {
                parameters, body, ..
            } = expr(id.expression())?
            else {
                return None;
            };
            let ty = checker.typed.expression_type(id)?;
            let UnitTypeKind::Function {
                parameters: formals,
                return_type,
                ..
            } = checker.typed.types().get(ty)?
            else {
                return None;
            };
            let mut captures = checker.captures_of(id.expression());
            let capture = captures.next()?;
            if !parameters.is_empty()
                || !formals.is_empty()
                || checker.typed.types().get(*return_type)
                    != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                || captures.next().is_some()
                || capture.lambda() != id
                || capture.source() != UnitClosureCaptureSource::Symbol(watch.roots[side])
                || capture.mode() != ClosureCaptureMode::Shared
                || capture.effect() != ClosureCaptureEffect::Borrow
                || capture.borrow_kind() != Some(LoanKind::Shared)
                || checker.typed.symbol_type(watch.roots[side]) != Some(capture.ty())
                || !checker.is_move_only_variable(watch.roots[side])
            {
                return None;
            }
            let body = UnitStatementId::new(source, *body);
            let read =
                checked_borrow_reader(checker, owner, body, watch.roots[side], capture.ty())?;
            Some((
                Callable {
                    descriptor,
                    body,
                    ty,
                },
                capture,
                read,
            ))
        };
        let (initial, xs, read_xs) = check(0)?;
        let (fresh, ys, read_ys) = check(1)?;
        let terminal = checker.typed.call(watch.terminal)?;
        let Expression::Call {
            callee, arguments, ..
        } = expr(watch.terminal.expression())?
        else {
            return None;
        };
        let callee = ast.expressions().get(*callee).ok()?;
        if !matches!(callee.payload(), Expression::Name)
            || checker.reference_symbol(callee.span()) != Some(watch.holder)
            || !arguments.is_empty()
            || terminal.target() != UnitCallTarget::FunctionValue
            || !normal_call(checker, watch.terminal, terminal)
            || read_xs.0.target() != read_ys.0.target()
            || read_xs.1 == read_ys.1
        {
            return None;
        }
        Some(Self {
            owner,
            callables: [initial, fresh],
            captures: [xs, ys],
            reader: [read_xs, read_ys],
            assignment: watch.assignment,
            rhs,
            terminal: watch.terminal,
        })
    }
}
