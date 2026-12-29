//! One normal direct root-place Borrow in the common tail of the authenticated loop.
//! Reuse actual pending loan and cleanup tape; no callable-environment authority.
use super::*;
use crate::ownership_checking::compilation_unit::dataflow::drop_planner::{
    DropPlanner, action_source::ActionHandle,
};
use crate::{
    name_resolution::{DeclarationId, SymbolKind},
    ownership_checking::{
        LoanKind, UnitDropPoint, UnitIterationCleanupAction as Action, UnitLoanFact, UnitLoanTarget,
    },
    type_checking::{CallableResultSource, ExpressionCategory, ParameterMode, UnitCallTarget},
};

#[derive(Clone, Copy)]
pub(super) struct Site {
    pub(super) root: UnitSymbolId,
    pub(super) call: UnitExpressionId,
    argument: UnitExpressionId,
    pub(super) argument_span: Span,
    callee: DeclarationId,
    formal: Span,
    call_span: Span,
}

impl Site {
    pub(super) fn find(
        checker: &Checker<'_>,
        outer: UnitSymbolId,
        tail: &[ExpressionId],
    ) -> Option<Self> {
        let mut sites = tail
            .iter()
            .filter_map(|&id| Self::checked(checker, outer, id));
        let site = sites.next()?;
        sites.next().is_none().then_some(site)
    }

    fn checked(checker: &Checker<'_>, outer: UnitSymbolId, id: ExpressionId) -> Option<Self> {
        let ast = checker.parsed.ast();
        let node = ast.expressions().get(id).ok()?;
        let Expression::Call { arguments, .. } = node.payload() else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let operand = ast.expressions().get(argument.value).ok()?;
        if !matches!(operand.payload(), Expression::Name)
            || argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
        {
            return None;
        }
        let place = checker.place(argument.value).ok()??;
        if !place.is_root() || place.root() != outer {
            return None;
        }
        let call = checker.unit_expression(id);
        let argument = checker.unit_expression(argument.value);
        let descriptor = checker.typed.call(call)?;
        let UnitCallTarget::Declaration(callee) = descriptor.target() else {
            return None;
        };
        let row = checker.names.index().declarations().get(callee.index())?;
        let signature = checker.typed.signatures().declaration(callee)?.callable()?;
        let [formal] = signature.parameters() else {
            return None;
        };
        let [mapping] = descriptor.arguments() else {
            return None;
        };
        let resource = checker.typed.symbol_type(outer)?;
        let unit = checker.typed.types().builtin(BuiltinType::Unit)?;
        let [contract] = checker.contracts_by_call.get(&call)?.as_slice() else {
            return None;
        };
        let source_declaration = checker.parsed.roots().iter().any(|item| {
            let Ok(node) = ast.items().get(*item) else {
                return false;
            };
            let Item::Function {
                name: crate::parser::NameMarker::Present(marker),
                form: FunctionForm::Explicit { .. },
                extension_receiver: None,
                type_parameters,
                ..
            } = node.payload()
            else {
                return false;
            };
            *marker == row.name_span() && type_parameters.is_empty()
        });
        if row.id() != callee
            || row.source_unit() != checker.source_unit
            || row.kind() != SymbolKind::Function
            || !source_declaration
            || !signature.has_body()
            || descriptor.expression() != call
            || descriptor.receiver().is_some()
            || !descriptor.instance().type_arguments().is_empty()
            || descriptor.return_type() != unit
            || descriptor.result_source() != CallableResultSource::Owned
            || descriptor.borrow_return().is_some()
            || descriptor.aborts()
            || checker.typed.expression_falls_through(call) != Some(true)
            || checker.typed.expression_type(argument) != Some(resource)
            || checker.typed.is_resource_type(resource) != Some(true)
            || formal.mode() != ParameterMode::Borrow
            || formal.ty() != resource
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.mode() != ParameterMode::Borrow
            || mapping.parameter_type() != resource
            || mapping.category() != ExpressionCategory::Place
            || mapping.crosses_thread()
            || checker.typed.expression_category(argument) != Some(ExpressionCategory::Place)
            || contract.call() != call
            || contract.argument() != argument
            || contract.parameter_index() != 0
            || contract.parameter_type() != resource
            || contract.kind()
                != crate::ownership_checking::UnitCallArgumentOwnershipKind::SharedLoan
            || contract.category() != ExpressionCategory::Place
            || contract.crosses_thread()
            || contract.parameter_span() != Some(formal.span())
            || contract.loan_begin_span() != operand.span()
            || contract.argument_span() != operand.span()
            || contract.call_span() != node.span()
        {
            return None;
        }
        Some(Self {
            root: outer,
            call,
            argument,
            argument_span: operand.span(),
            callee,
            formal: formal.span(),
            call_span: node.span(),
        })
    }
}

impl Probe {
    pub(super) fn common_ready(&self) -> bool {
        match (self.common, &self.common_receipt) {
            (None, None) => !self.common_seen,
            (Some(site), Some(receipt)) => {
                self.common_seen
                    && site.call == receipt.call()
                    && site.argument == receipt.argument()
                    && site.callee == receipt.callee()
                    && matches!(receipt.loan().target(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == site.root)
            }
            _ => false,
        }
    }
}

pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct BeforeReturn {
    site: Site,
    outers: Vec<OwnedValue>,
    loan: UnitLoanFact,
    at: ActionHandle,
}

impl DropPlanner<'_, '_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn before_common_outer_borrow_return(
        &mut self,
        id: ExpressionId,
        state: &ValueState,
    ) -> Option<BeforeReturn> {
        let call = self.checker.unit_expression(id);
        let watch = self.partial_resource.fresh_loop.as_mut()?;
        let outer = watch.outer.as_mut()?;
        let site = outer.common.filter(|site| site.call == call)?;
        if outer.common_seen {
            outer.refused = true;
            return None;
        }
        outer.common_seen = true;
        let checked = (|| {
            if outer.refused
                || outer.split.is_none()
                || outer.transfer_seen
                || outer.natural
                || !matches!(
                    outer.guard.role,
                    TransferExit::Continue | TransferExit::Break
                )
                || self.loop_boundaries != [watch.frame - 1]
                || !self.checker.entered_calls.contains(&call)
                || self.checker.call_dispatch.get(&call) != Some(&true)
                || !self.checker.completed_arguments.contains(&site.argument)
                || state.pending_borrows.as_slice() != [(id, site.root)]
                || !state.pending_temporaries.is_empty()
                || !state.pending_capture_borrows.is_empty()
                || !state.pending_borrow_results.is_empty()
                || !state.borrow_bindings.is_empty()
                || !state.borrow_call_transports.is_empty()
                || !state.borrow_binding_transports.is_empty()
                || !state.borrow_forward_transports.is_empty()
                || !state.replacements.is_empty()
                || !state.closures.is_empty()
                || !state.iterations.is_empty()
                || state.this.is_some()
            {
                return None;
            }
            // The carrier was intersected out at the split. Observe only
            // the original one/two invariant roots, in their actual order.
            if !outer.same_outers(&state.values) {
                return None;
            }
            let [pending] = state.pending_loans.as_slice() else {
                return None;
            };
            let Action::EndCallLoan(loan) = &pending.0 else {
                return None;
            };
            let place = self.checker.place(site.argument.expression()).ok()??;
            let at = self.iteration_actions.finite_cleanup_checkpoint();
            if !place.is_root()
                || place.root() != site.root
                || loan.call() != site.call
                || loan.argument() != site.argument
                || loan.kind() != LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Place(place)
                || loan.parameter_span() != Some(site.formal)
                || loan.begin_span() != site.argument_span
                || loan.end_span() != site.call_span
                || pending.1 != self.loop_boundaries.len()
                || !pending.2.as_ref().is_some_and(|begin| begin.precedes(&at))
            {
                return None;
            }
            Some(BeforeReturn {
                site,
                outers: state.values.clone(),
                loan: loan.clone(),
                at,
            })
        })();
        if checked.is_none() {
            outer.refused = true;
        }
        checked
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn after_common_outer_borrow_return(
        &mut self,
        observation: Option<BeforeReturn>,
        state: &ValueState,
    ) {
        let Some(observation) = observation else {
            return;
        };
        let Some(watch) = self.partial_resource.fresh_loop.as_mut() else {
            return;
        };
        let Some(outer) = watch.outer.as_mut() else {
            return;
        };
        let point = UnitDropPoint::CallReturn(observation.site.call);
        let end = self.iteration_actions.finite_cleanup_checkpoint();
        let valid = !outer.refused
            && outer.common_seen
            && outer.common_receipt.is_none()
            && outer.common.is_some_and(|site| {
                site.call == observation.site.call
                    && site.argument == observation.site.argument
                    && site.callee == observation.site.callee
                    && site.root == observation.site.root
            })
            && self.loop_boundaries == [watch.frame - 1]
            && outer.outer_only(state)
            && state.values.len() == observation.outers.len()
            && state
                .values
                .iter()
                .zip(&observation.outers)
                .all(|(actual, before)| retained_callback::same_live_value(actual, before))
            && state.borrow_call_transports.is_empty()
            && state.borrow_binding_transports.is_empty()
            && state.borrow_forward_transports.is_empty()
            && self
                .iteration_actions
                .exact_cleanup_cut::<1>([&observation.at, &end], self.checker.source_unit)
                == Some([(point, Action::EndCallLoan(observation.loan.clone()))]);
        if !valid {
            outer.refused = true;
            return;
        }
        outer.common_receipt = Some(MixedLoopOuterBorrow::new(
            observation.site.call,
            observation.site.argument,
            observation.site.callee,
            observation.loan,
        ));
    }
}
