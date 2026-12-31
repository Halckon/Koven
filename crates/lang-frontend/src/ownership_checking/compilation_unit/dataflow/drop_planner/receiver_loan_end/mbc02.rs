//! Ordinary MBC02: exact normal retirement of one direct withValue Shared inline-field print.
use super::*;
use crate::{
    ownership_checking::{ClosureCaptureMode, UnitClosureCaptureSource},
    parser::{Statement, VariableKind},
    source::SourceId,
    type_checking::{
        Copyability, ExpressionCategory, IntrinsicTypeConstructor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitExpressionId,
    },
};

/// Identifies a candidate direct Map callback field-print site; identity alone grants no loan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mbc02Site {
    /// Source file identity of the enclosing query and callback.
    pub source: SourceId,
    /// The direct Map withValue query expression.
    pub query: UnitExpressionId,
    /// The query's direct synchronous lambda action expression.
    pub action: UnitExpressionId,
    /// The Shared value-class formal bound by that action.
    pub formal: UnitSymbolId,
    /// The action's selected print call.
    pub call: UnitExpressionId,
    /// The exact field-projection operand delivered to the print call.
    pub operand: UnitExpressionId,
    /// The declaration symbol of the immutable String field read through a Shared loan.
    pub field: UnitSymbolId,
}

pub(super) fn exact(
    planner: &DropPlanner<'_, '_>,
    lambda: Option<ExpressionId>,
    no_iterations: bool,
    site: Mbc02Site,
    loan: &UnitLoanFact,
) -> Option<()> {
    let checker = planner.checker;
    let typed = checker.typed;
    let ast = checker.parsed.ast();
    if lambda != Some(site.action.expression())
        || site.source != checker.parsed.source_id()
        || [site.query, site.action, site.call, site.operand]
            .iter()
            .any(|id| id.source_unit() != checker.source_unit)
        || site.formal.source_unit() != checker.source_unit
        || !no_iterations
        || !planner.loop_boundaries.is_empty()
        || checker.constant_control
        || !checker.diagnostics.is_empty()
        || !checker.entered_calls.contains(&site.call)
        || checker.call_dispatch.get(&site.call) != Some(&true)
        || !checker.completed_arguments.contains(&site.operand)
        || loan.call() != site.call
        || loan.argument() != site.operand
        || loan.kind() != LoanKind::Shared
    {
        return None;
    }
    let ordinal = checker
        .callback_prefix
        .map_sites
        .get(&site.query)
        .copied()
        .flatten()?;
    let map = typed.map_with_values().get(ordinal)?;
    if checker
        .callback_prefix
        .map_actions
        .get(&site.action)
        .copied()
        .flatten()
        != Some(ordinal)
    {
        return None;
    }
    if map.expression() != site.query
        || map.action() != site.action
        || checker.symbol_kind(site.formal) != Some(SymbolKind::LambdaParameter)
        || checker.bindings.get(&site.formal)?.kind() != OwnershipBindingKind::Shared
        || typed.symbol_type(site.formal) != Some(map.value_type())
        || typed.expression_type(site.action) != Some(map.action_type())
    {
        return None;
    }
    let UnitTypeKind::Function {
        parameters,
        return_type,
        move_only: false,
    } = typed.types().get(map.action_type())?
    else {
        return None;
    };
    let [parameter] = parameters.as_slice() else {
        return None;
    };
    let unit = typed.types().builtin(BuiltinType::Unit)?;
    let string = typed.types().builtin(BuiltinType::String)?;
    if parameter.mode() != ParameterMode::Borrow
        || parameter.ty() != map.value_type()
        || *return_type != unit
    {
        return None;
    }
    let Expression::Lambda {
        parameters,
        arrow_span: Some(_),
        ..
    } = ast
        .expressions()
        .get(site.action.expression())
        .ok()?
        .payload()
    else {
        return None;
    };
    let [formal_span] = parameters.as_slice() else {
        return None;
    };
    if checker
        .symbols_by_span
        .get(&super::super::super::span_key(*formal_span))
        != Some(&site.formal)
    {
        return None;
    }
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = typed.types().get(map.value_type())?
    else {
        return None;
    };
    let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
    if !arguments.is_empty()
        || !nominal.type_parameters().is_empty()
        || nominal.kind() != NominalKind::ValueClass
        || typed.copyability(map.value_type()) != Copyability::MoveOnly
        || checker.mbc02_primary_val_type(*declaration, site.field) != Some(string)
        || checker.field_kinds.get(&site.field) != Some(&VariableKind::Val)
    {
        return None;
    }
    let rows = checker.imported_grouped_field_rows();
    let projection = rows.unique_projection(site.operand)?;
    let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
        return None;
    };
    let receiver_node = ast.expressions().get(receiver.expression()).ok()?;
    let operand_node = ast.expressions().get(site.operand.expression()).ok()?;
    if receiver.source_unit() != checker.source_unit
        || rows.has_non_null(receiver)
        || rows.has_non_null(site.operand)
        || !matches!(receiver_node.payload(), Expression::Name)
        || !matches!(operand_node.payload(), Expression::Member { receiver: actual, safe: false, .. } if *actual == receiver.expression())
        || checker.reference_symbol(receiver_node.span()) != Some(site.formal)
        || typed.expression_type(receiver) != Some(map.value_type())
        || projection.expression() != site.operand
        || projection.kind() != UnitAggregateProjectionKind::Field
        || projection.field() != site.field
        || projection.ty() != string
        || typed.expression_category(site.operand) != Some(ExpressionCategory::Place)
    {
        return None;
    }
    // The unique typed Field, authored formal receiver and exact source loan
    // already establish this place. Do not re-enter generic place resolution,
    // which would rescan all aggregate projections for this same operand.
    if !matches!(loan.target(), UnitLoanTarget::Place(place)
        if place.root() == site.formal && place.as_field_path() == Some(&[site.field][..]))
    {
        return None;
    }
    let call = typed.call(site.call)?;
    let [parameter] = call.arguments() else {
        return None;
    };
    let [contract] = checker.contracts_by_call.get(&site.call)?.as_slice() else {
        return None;
    };
    let call_node = ast.expressions().get(site.call.expression()).ok()?;
    let Expression::Call { arguments, .. } = call_node.payload() else {
        return None;
    };
    let [argument] = arguments.as_slice() else {
        return None;
    };
    (call.expression() == site.call
        && matches!(call.target(), UnitCallTarget::External(_))
        && call.prints_line()
        && !call.aborts()
        && call.receiver().is_none()
        && call.return_type() == unit
        && call.result_source() == CallableResultSource::Owned
        && argument.value == site.operand.expression()
        && parameter.argument_index() == 0
        && parameter.parameter_index() == 0
        && parameter.mode() == ParameterMode::Borrow
        && parameter.parameter_type() == string
        && contract.call() == site.call
        && contract.argument() == site.operand
        && contract.parameter_index() == 0
        && contract.parameter_type() == string
        && contract.kind() == super::super::super::UnitCallArgumentOwnershipKind::SharedLoan
        && !contract.crosses_thread()
        && loan.begin_span() == operand_node.span()
        && loan.end_span() == call_node.span())
    .then_some(())
}

// The actual pending child has already been acquired by register_iteration_pending_loans
// and is now removed at this exact normal call-return edge. No other Lambda is admitted.
impl DropPlanner<'_, '_> {
    pub(super) fn mbc02_inline_field_return(
        &self,
        lambda: Option<ExpressionId>,
        no_iterations: bool,
        loan: &UnitLoanFact,
    ) -> bool {
        self.mbc02_site(lambda, no_iterations, loan).is_some()
    }

    fn mbc02_site(
        &self,
        lambda: Option<ExpressionId>,
        no_iterations: bool,
        loan: &UnitLoanFact,
    ) -> Option<Mbc02Site> {
        let checker = self.checker;
        let typed = checker.typed;
        let action = checker.unit_expression(lambda?);
        let ordinal = checker
            .callback_prefix
            .map_actions
            .get(&action)
            .copied()
            .flatten()?;
        let map = typed.map_with_values().get(ordinal)?;
        let query = map.expression();
        let ast = checker.parsed.ast();
        let query_node = ast.expressions().get(query.expression()).ok()?;
        let Expression::Call {
            callee, arguments, ..
        } = query_node.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = ast.expressions().get(*callee).ok()?.payload()
        else {
            return None;
        };
        let [key, callback] = arguments.as_slice() else {
            return None;
        };
        if *receiver != map.receiver().expression()
            || key.value != map.key().expression()
            || callback.value != action.expression()
            || arguments
                .iter()
                .any(|arg| arg.mode_marker.is_some() || arg.named_prefix.is_some())
        {
            return None;
        }
        let action_node = ast.expressions().get(action.expression()).ok()?;
        let Expression::Lambda {
            parameters, body, ..
        } = action_node.payload()
        else {
            return None;
        };
        let [formal_span] = parameters.as_slice() else {
            return None;
        };
        let formal = *checker
            .symbols_by_span
            .get(&super::super::super::span_key(*formal_span))?;
        let field = checker
            .imported_grouped_field_rows()
            .unique_projection(loan.argument())?
            .field();
        let site = Mbc02Site {
            source: checker.parsed.source_id(),
            query,
            action,
            formal,
            call: loan.call(),
            operand: loan.argument(),
            field,
        };
        exact(self, lambda, no_iterations, site, loan)?;

        // Only one actual straight-line field print and optionally one ordinary
        // independent Shared String capture print. No nesting, escaping, or
        // unrelated control here, and no new closure kind.
        let Statement::LambdaBody { elements } = ast.statements().get(*body).ok()?.payload() else {
            return None;
        };
        let mut captures = checker.capture_index.for_lambda(action);
        let capture = captures.next().map(|(_, row)| row);
        if captures.next().is_some() || elements.len() != 1 + usize::from(capture.is_some()) {
            return None;
        }
        let string = typed.types().builtin(BuiltinType::String)?;
        let captured = if let Some(capture) = capture {
            let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
                return None;
            };
            if symbol == formal
                || symbol.source_unit() != checker.source_unit
                || capture.mode() != ClosureCaptureMode::Shared
                || capture.borrow_kind() != Some(LoanKind::Shared)
                || capture.ty() != string
                || !checker.bindings.contains_key(&symbol)
            {
                return None;
            }
            Some(symbol)
        } else {
            None
        };
        let mut field_count = 0;
        let mut capture_count = 0;
        for statement in elements {
            let Statement::Expression { expression } =
                ast.statements().get(*statement).ok()?.payload()
            else {
                return None;
            };
            let call = checker.unit_expression(*expression);
            if call == site.call {
                field_count += 1;
                continue;
            }
            let row = typed.call(call)?;
            let [parameter] = row.arguments() else {
                return None;
            };
            let Expression::Call { arguments, .. } =
                ast.expressions().get(*expression).ok()?.payload()
            else {
                return None;
            };
            let [arg] = arguments.as_slice() else {
                return None;
            };
            let arg_node = ast.expressions().get(arg.value).ok()?;
            if arg.mode_marker.is_some()
                || arg.named_prefix.is_some()
                || !matches!(arg_node.payload(), Expression::Name)
                || checker.reference_symbol(arg_node.span()) != captured
                || captured.is_none()
                || !matches!(row.target(), UnitCallTarget::External(_))
                || !row.prints_line()
                || row.aborts()
                || row.receiver().is_some()
                || parameter.mode() != ParameterMode::Borrow
                || parameter.parameter_type() != string
                || checker.call_dispatch.get(&call) != Some(&true)
                || !checker
                    .completed_arguments
                    .contains(&checker.unit_expression(arg.value))
            {
                return None;
            }
            capture_count += 1;
        }
        if field_count != 1
            || capture_count != usize::from(captured.is_some())
            || !checker.visited_lambdas.contains(&action)
            || !checker.entered_calls.contains(&query)
            || checker.call_dispatch.get(&query) != Some(&true)
            || !checker.completed_arguments.contains(&map.key())
            || !checker.completed_arguments.contains(&action)
            || map.action() != action
        {
            return None;
        }
        let map_node = ast.expressions().get(map.receiver().expression()).ok()?;
        if !matches!(map_node.payload(), Expression::Name) {
            return None;
        }
        let map_root = checker.reference_symbol(map_node.span())?;
        let map_type = typed.expression_type(map.receiver())?;
        if !matches!(typed.types().get(map_type), Some(UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Map | IntrinsicTypeConstructor::MutableMap,
            arguments,
        }) if arguments.as_slice() == [map.key_type(), map.value_type()])
            || typed.symbol_type(map_root) != Some(map_type)
        {
            return None;
        }
        if map_root == formal || Some(map_root) == captured {
            return None;
        }
        let rows = self.pending_loan_registrations.get()?;
        let [source] = rows.get(&(query, map.receiver()))?.as_slice() else {
            return None;
        };
        let [actual] = rows.get(&(site.call, site.operand))?.as_slice() else {
            return None;
        };
        if *actual != loan
            || source.call() != query
            || source.argument() != map.receiver()
            || source.kind() != LoanKind::Shared
            || source.begin_span() != map_node.span()
            || source.end_span() != ast.expressions().get(query.expression()).ok()?.span()
            || !matches!(source.target(), UnitLoanTarget::Place(place)
                if place.is_root() && place.root() == map_root)
        {
            return None;
        }
        Some(site)
    }
}
