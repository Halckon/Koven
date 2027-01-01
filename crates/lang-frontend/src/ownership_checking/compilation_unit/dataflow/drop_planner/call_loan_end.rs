//! 普通直接调用的观测切片；从实际 pending loan 和同一 cleanup 序列发布。
use super::{DropPlanner, PlannerDropPoint, TemporaryArgumentUnwinds, ValueState};
use crate::{
    ast::ExpressionId,
    name_resolution::SymbolKind,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureSource,
        UnitDirectCallLoanEndFact, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitLoanFact, UnitLoanTarget,
    },
    parser::{Expression, IntegerLiteralKind, LiteralKind, PrefixOperator},
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory,
        IntrinsicTypeConstructor, NominalKind, ParameterMode, StringOperationKind,
        UnitCallDescriptor, UnitCallReceiverOrigin, UnitCallTarget, UnitExpressionId, UnitTypeKind,
    },
};
use std::collections::BTreeMap;

mod cleanup_receipts;
mod computed_scalar;
mod concat_prefix;
mod held_loop_print;
pub(super) use held_loop_print::HeldLiteralLocals;
mod imported_boolean;
mod imported_grouped_field;
mod named_result_argument;
pub(super) use imported_boolean::ImportedBooleanSites;
#[cfg(test)]
pub(super) mod imported_selector_observation;
mod projected_map_print;
mod signed_driver;

#[derive(Clone, Copy, PartialEq, Eq)]
enum OwnedResultTemporaryKind {
    UnitClass,
    ScalarString,
}

impl DropPlanner<'_, '_> {
    fn direct_call_for_loan(
        &self,
        loan: &UnitLoanFact,
        kind: LoanKind,
    ) -> Option<&UnitCallDescriptor> {
        self.checker.typed.call(loan.call()).filter(|call| {
            loan.kind() == kind
                && (matches!(
                    call.target(),
                    UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                ) || kind == LoanKind::Exclusive
                    && matches!(call.target(), UnitCallTarget::External(_)))
                && call.result_source() == CallableResultSource::Owned
                && self
                    .checker
                    .borrow_result_call(loan.argument().expression())
                    .is_none()
        })
    }

    /// Both explicitly supported String inputs use exactly the existing trusted
    /// unary normal print contract. This is not general external-call authority.
    fn trusted_string_print(
        &self,
        loan: &UnitLoanFact,
    ) -> Option<crate::type_checking::UnitTypeId> {
        let call = loan.call();
        let argument = loan.argument();
        if call.source_unit() != self.checker.source_unit
            || argument.source_unit() != self.checker.source_unit
            || loan.kind() != LoanKind::Shared
            || self.checker.call_dispatch.get(&call) != Some(&true)
            || !self.checker.entered_calls.contains(&call)
            || !self.checker.completed_arguments.contains(&argument)
        {
            return None;
        }
        let typed = self.checker.typed;
        let consumer = typed.call(call)?;
        let string = typed.types().builtin(BuiltinType::String)?;
        let unit = typed.types().builtin(BuiltinType::Unit)?;
        let [parameter] = consumer.arguments() else {
            return None;
        };
        let [contract] = self.checker.contracts_by_call.get(&call)?.as_slice() else {
            return None;
        };
        (consumer.expression() == call
            && matches!(consumer.target(), UnitCallTarget::External(_))
            && consumer.prints_line()
            && !consumer.aborts()
            && consumer.receiver().is_none()
            && consumer.return_type() == unit
            && consumer.result_source() == CallableResultSource::Owned
            && parameter.argument_index() == 0
            && parameter.parameter_index() == 0
            && parameter.mode() == ParameterMode::Borrow
            && parameter.parameter_type() == string
            && contract.call() == call
            && contract.argument() == argument
            && contract.parameter_index() == 0
            && contract.parameter_type() == string
            && contract.kind() == super::UnitCallArgumentOwnershipKind::SharedLoan
            && !contract.crosses_thread()
            && typed.expression_type(argument) == Some(string))
        .then_some(string)
    }

    fn observes_owned_string_print_return(&self, loan: &UnitLoanFact) -> bool {
        let Some(string) = self.trusted_string_print(loan) else {
            return false;
        };
        let argument = loan.argument();
        loan.target() == &UnitLoanTarget::Temporary(argument)
            && self.checker.call_dispatch.get(&argument) == Some(&true)
            && self.checker.entered_calls.contains(&argument)
            && self.is_move_only_temporary(argument.expression())
            && self.checker.typed.call(argument).is_some_and(|producer| {
                producer.expression() == argument
                    && matches!(
                        producer.target(),
                        UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                    )
                    && (producer.receiver().is_none()
                        || self.iteration_actions.string_receiver_retired(argument))
                    && !producer.aborts()
                    && producer.result_source() == CallableResultSource::Owned
                    && producer.return_type() == string
            })
    }

    fn named_string_print_root(
        &self,
        loan: &UnitLoanFact,
    ) -> Option<crate::name_resolution::UnitSymbolId> {
        let string = self.trusted_string_print(loan)?;
        let argument = loan.argument();
        let UnitLoanTarget::Place(target) = loan.target() else {
            return None;
        };
        let node = self
            .checker
            .parsed
            .ast()
            .expressions()
            .get(argument.expression())
            .ok()?;
        let exact = self.checker.place(argument.expression()).ok()??;
        let root = target.root();
        (matches!(node.payload(), Expression::Name)
            && exact == *target
            && target.is_root()
            && self.checker.symbol_kind(root) == Some(SymbolKind::Variable)
            && self.checker.typed.symbol_type(root) == Some(string)
            && self.checker.typed.expression_category(argument) == Some(ExpressionCategory::Place)
            && self.is_observable_owned_loan_root(root))
        .then_some(root)
    }

    /// A one-field projection of an imported shared class borrow. The
    /// registered call token names the child, not the inherited parameter loan.
    fn observes_imported_string_field_print(&self, loan: &UnitLoanFact) -> bool {
        let Some(string) = self.trusted_string_print(loan) else {
            return false;
        };
        let argument = loan.argument();
        let UnitLoanTarget::Place(target) = loan.target() else {
            return false;
        };
        let typed = self.checker.typed;
        let ast = self.checker.parsed.ast();
        let Some(projection) = self.imported_string_field_print_projection(loan, string) else {
            return false;
        };
        let crate::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) =
            projection.receiver()
        else {
            return false;
        };
        let root = target.root();
        if receiver.source_unit() != self.checker.source_unit
            || root.source_unit() != self.checker.source_unit
            || !ast
                .expressions()
                .get(receiver.expression())
                .is_ok_and(|node| matches!(node.payload(), Expression::Name))
            || self.checker.symbol_kind(root) != Some(SymbolKind::ValueParameter)
            || !self.checker.bindings.get(&root).is_some_and(|binding| {
                binding.kind() == crate::ownership_checking::OwnershipBindingKind::Shared
            })
            || typed.expression_category(argument) != Some(ExpressionCategory::Place)
            || projection.ty() != string
            || target.as_field_path() != Some(&[projection.field()][..])
            || !self
                .checker
                .place(argument.expression())
                .is_ok_and(|actual| actual.as_ref() == Some(target))
            || !self
                .checker
                .place(receiver.expression())
                .is_ok_and(|actual| {
                    actual.is_some_and(|place| place.is_root() && place.root() == root)
                })
        {
            return false;
        }
        let Some(owner) = typed.symbol_type(root) else {
            return false;
        };
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed.types().get(owner)
        else {
            return false;
        };
        arguments.is_empty()
            && typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| {
                    nominal.kind() == NominalKind::Class
                        && nominal.fields().iter().any(|field| {
                            field.symbol() == projection.field() && field.ty() == string
                        })
                })
    }

    // Shared also admits proven temporary owners and field parents. Exclusive
    // remains root-only; both reuse registered tokens and the existing unwind traversal.
    /// A bounded ordinary direct borrow of an already completed owned Result.
    /// This qualifies the existing pending action, not a synthetic loan end.
    fn observes_owned_result_argument_return(
        &self,
        loan: &UnitLoanFact,
    ) -> Option<OwnedResultTemporaryKind> {
        let checker = self.checker;
        let typed = checker.typed;
        let call = loan.call();
        let operand = loan.argument();
        let consumer = self.direct_call_for_loan(loan, LoanKind::Shared)?;
        let producer = typed.call(operand)?;
        let [mapping] = consumer.arguments() else {
            return None;
        };
        let node = checker
            .parsed
            .ast()
            .expressions()
            .get(call.expression())
            .ok()?;
        let Expression::Call { arguments, .. } = node.payload() else {
            return None;
        };
        let [raw] = arguments.as_slice() else {
            return None;
        };
        let expressions = checker.parsed.ast().expressions();
        let Expression::Call {
            arguments: producer_arguments,
            ..
        } = expressions.get(operand.expression()).ok()?.payload()
        else {
            return None;
        };
        let result = producer.return_type();
        if call.source_unit() != checker.source_unit
            || operand != checker.unit_expression(raw.value)
            || loan.target() != &UnitLoanTarget::Temporary(operand)
            || raw.named_prefix.is_some()
            || raw.mode_marker.is_some()
            || consumer.expression() != call
            || producer.expression() != operand
            || consumer.receiver().is_some()
            || producer.receiver().is_some()
            || consumer.aborts()
            || producer.aborts()
            || consumer.prints_line()
            || producer.prints_line()
            || consumer.text_primitive().is_some()
            || producer.text_primitive().is_some()
            || producer_arguments.len() != producer.arguments().len()
            || !matches!(consumer.target(), UnitCallTarget::Declaration(_))
            || !matches!(producer.target(), UnitCallTarget::Declaration(_))
            || !consumer.instance().type_arguments().is_empty()
            || !producer.instance().type_arguments().is_empty()
            || producer.result_source() != CallableResultSource::Owned
            || Some(consumer.return_type()) != typed.types().builtin(BuiltinType::Unit)
            || checker.call_dispatch.get(&call) != Some(&true)
            || checker.call_dispatch.get(&operand) != Some(&true)
            || !checker.completed_arguments.contains(&operand)
            || mapping.argument_index() != 0
            || mapping.parameter_index() != 0
            || mapping.mode() != ParameterMode::Borrow
            || mapping.category() != ExpressionCategory::Temporary
            || mapping.crosses_thread()
            || mapping.parameter_type() != result
            || typed.expression_type(operand) != Some(result)
            || typed.expression_category(operand) != Some(ExpressionCategory::Temporary)
            || typed.copyability(result) != Copyability::MoveOnly
        {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(result)?
        else {
            return None;
        };
        let [success, error] = arguments.as_slice() else {
            return None;
        };
        if *declaration != checker.names.builtin_result_declaration()?
            || typed.is_resource_type(*error) != Some(false)
        {
            return None;
        }
        let kind = if matches!(
            typed.types().get(*success),
            Some(UnitTypeKind::Builtin(
                BuiltinType::Int | BuiltinType::Boolean
            ))
        ) && Some(*error) == typed.types().builtin(BuiltinType::String)
            && typed.copyability(*success) == Copyability::Copyable
            && typed.copyability(*error) == Copyability::MoveOnly
            && typed.is_resource_type(*success) == Some(false)
        {
            // Use the one actual source-qualified Shared argument registration
            // and contract, not a loan inferred from the Result's type.
            let [contract] = checker.contracts_by_call.get(&call)?.as_slice() else {
                return None;
            };
            let [registered] = self
                .pending_loan_registrations
                .get()?
                .get(&(call, operand))?
                .as_slice()
            else {
                return None;
            };
            let producer_node = expressions.get(operand.expression()).ok()?;
            if *registered != loan
                || contract.call() != call
                || contract.argument() != operand
                || contract.parameter_index() != 0
                || contract.parameter_type() != result
                || contract.category() != ExpressionCategory::Temporary
                || contract.kind() != super::UnitCallArgumentOwnershipKind::SharedLoan
                || contract.crosses_thread()
                || contract.argument_span() != producer_node.span()
                || contract.call_span() != node.span()
                || contract.loan_begin_span() != loan.begin_span()
                || contract.parameter_span() != loan.parameter_span()
                || loan.begin_span() != producer_node.span()
                || loan.end_span() != node.span()
                || !checker.entered_calls.contains(&call)
                || !checker.entered_calls.contains(&operand)
            {
                return None;
            }
            OwnedResultTemporaryKind::ScalarString
        } else {
            // Keep the previous Unit/nonresource ordinary class admission.
            if Some(*success) != typed.types().builtin(BuiltinType::Unit) {
                return None;
            }
            let UnitTypeKind::Nominal {
                declaration,
                arguments,
            } = typed.types().get(*error)?
            else {
                return None;
            };
            if !arguments.is_empty()
                || typed
                    .signatures()
                    .declaration(*declaration)?
                    .nominal()?
                    .kind()
                    != NominalKind::Class
            {
                return None;
            }
            OwnedResultTemporaryKind::UnitClass
        };
        for (index, (argument, parameter)) in producer_arguments
            .iter()
            .zip(producer.arguments())
            .enumerate()
        {
            let expression = checker.unit_expression(argument.value);
            let literal = match expressions.get(argument.value).ok()?.payload() {
                Expression::Literal(LiteralKind::Boolean(_)) => BuiltinType::Boolean,
                Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed)) => {
                    BuiltinType::Int
                }
                Expression::Prefix {
                    operator: PrefixOperator::Minus,
                    operand: literal,
                    ..
                } if kind == OwnedResultTemporaryKind::ScalarString
                    && matches!(
                        expressions.get(*literal).ok()?.payload(),
                        Expression::Literal(LiteralKind::Integer(IntegerLiteralKind::Unsuffixed))
                    )
                    && typed.expression_type(checker.unit_expression(*literal))
                        == typed.types().builtin(BuiltinType::Int) =>
                {
                    BuiltinType::Int
                }
                _ => return None,
            };
            let ty = parameter.parameter_type();
            if (argument.named_prefix.is_some()
                && (kind != OwnedResultTemporaryKind::ScalarString
                    || self.named_singleton_result_argument(operand).is_none()))
                || argument.mode_marker.is_some()
                || parameter.argument_index() != index
                || parameter.parameter_index() != index
                || !matches!(
                    parameter.mode(),
                    ParameterMode::Value | ParameterMode::Borrow
                )
                || parameter.category() != ExpressionCategory::Temporary
                || parameter.crosses_thread()
                || typed.types().get(ty) != Some(&UnitTypeKind::Builtin(literal))
                || typed.expression_type(expression) != Some(ty)
                || !checker.completed_arguments.contains(&expression)
            {
                return None;
            }
        }
        Some(kind)
    }

    fn observes_call_loan(
        &self,
        loan: &UnitLoanFact,
        kind: LoanKind,
        control_transfer: bool,
    ) -> bool {
        if !control_transfer
            && kind == LoanKind::Shared
            && loan.kind() == LoanKind::Shared
            && (self.observes_owned_string_print_return(loan)
                || self.named_string_print_root(loan).is_some()
                || self.observes_imported_string_field_print(loan)
                || self.observes_imported_boolean_selector(loan))
        {
            return true;
        }
        if self
            .direct_call_for_loan(loan, kind)
            .is_none_or(|call| call.receiver().is_some())
        {
            return false;
        }
        // 在 canonical_borrow_place/temporary_projection_owner 之前核对真实 operand。
        // 目标表示本身无法区分投影 backing、borrow binding 或 provider 的来源。
        let mut operand = loan.argument().expression();
        loop {
            let Ok(node) = self.checker.parsed.ast().expressions().get(operand) else {
                return false;
            };
            match node.payload() {
                Expression::Group { expression } => operand = *expression,
                Expression::Name => {
                    if kind == LoanKind::Shared
                        && matches!(loan.target(), UnitLoanTarget::Temporary(owner) if *owner == loan.argument())
                        && self.checker.typed.expression_category(loan.argument())
                            == Some(ExpressionCategory::Place)
                    {
                        // A Copyable nullable conversion of the name has its own temporary loan.
                        return true;
                    }
                    let Ok(Some(place)) = self.checker.place(operand) else {
                        return false;
                    };
                    return place.is_root()
                        && self.is_observable_owned_loan_root(place.root())
                        && matches!(loan.target(), UnitLoanTarget::Place(target) if target == &place);
                }
                Expression::Member { .. } => {
                    // The field parent's cleanup obligation is independent of the loan target.
                    // Only a loan of the actual parent is observed by this field path.
                    return kind == LoanKind::Shared
                        && self
                            .call_temporary_field_parent(
                                loan.call().expression(),
                                loan.argument().expression(),
                                super::UnitCallArgumentOwnershipKind::SharedLoan,
                            )
                            .is_ok_and(|owner| {
                                owner.is_some_and(|owner| {
                                    matches!(loan.target(), UnitLoanTarget::Temporary(target)
                                if *target == self.checker.unit_expression(owner))
                                })
                            });
                }
                Expression::Call { .. } => {
                    if !control_transfer
                        && kind == LoanKind::Shared
                        && operand == loan.argument().expression()
                        && self.observes_owned_result_argument_return(loan).is_some()
                    {
                        return true;
                    }
                    let expression = self.checker.unit_expression(operand);
                    // The clone's receiver loan ended at its return. The pending
                    // loan borrows the result under the original grouped argument.
                    if control_transfer
                        && let Some(operation) = self.checker.typed.string_operation(expression)
                        && operation.kind() == StringOperationKind::Clone
                        && operation.result_mode() == ParameterMode::Value
                    {
                        return self.completed_string_argument(loan);
                    }
                    // The actual unwind can also expose a loan of an owned String
                    // result from a source call.
                    let owned_string_result = control_transfer
                        && self.checker.typed.call(expression).is_some_and(|call| {
                            matches!(
                                call.target(),
                                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
                            ) && call.result_source() == CallableResultSource::Owned
                                && self.checker.typed.types().get(call.return_type())
                                    == Some(&UnitTypeKind::Builtin(BuiltinType::String))
                        });
                    return kind == LoanKind::Shared
                        && (self
                            .checker
                            .construction_descriptors
                            .contains_key(&expression)
                            || owned_string_result)
                        && self.is_move_only_temporary(loan.argument().expression())
                        && matches!(loan.target(), UnitLoanTarget::Temporary(owner) if *owner == loan.argument());
                }
                Expression::Propagate { .. } => {
                    // Only the Ok edge lends its String to the pending call. A later
                    // transfer retires that actual loan before dropping the payload.
                    let typed = self.checker.typed;
                    return control_transfer
                        && kind == LoanKind::Shared
                        && loan.target() == &UnitLoanTarget::Temporary(loan.argument())
                        && self.is_move_only_temporary(loan.argument().expression())
                        && typed
                            .result_propagation(self.checker.unit_expression(operand))
                            .is_some_and(|result| {
                                typed.expression_type(loan.argument())
                                    == Some(result.success_type())
                                    && typed.types().get(result.success_type())
                                        == Some(&UnitTypeKind::Builtin(BuiltinType::String))
                            });
                }
                Expression::Lambda { .. } => {
                    // A formed direct callback has its own temporary and a
                    // distinct capture loan (released by the environment drop).
                    let mut captures = self.checker.captures_of(operand);
                    return kind == LoanKind::Shared
                        && matches!(loan.target(), UnitLoanTarget::Temporary(owner) if *owner == loan.argument())
                        && self.is_move_only_temporary(loan.argument().expression())
                        && captures.next().is_some_and(|capture| {
                            capture.mode() == ClosureCaptureMode::Shared
                                && capture.effect() == ClosureCaptureEffect::Borrow
                                && matches!(capture.source(), UnitClosureCaptureSource::Symbol(_))
                        })
                        && captures.next().is_none();
                }
                Expression::Binary { .. } => {
                    // The same actual normal pending-loan retirement and
                    // publication accept a bounded closed checked Int Add.
                    // Transfer edges keep the original predicate.
                    return !control_transfer
                        && kind == LoanKind::Shared
                        && self.observes_computed_scalar_return(loan, operand);
                }
                Expression::Literal(LiteralKind::Integer(_) | LiteralKind::Boolean(_)) => {
                    // Group traversal classifies the inner scalar, but the actual loan
                    // and the typed contract still name the original outer operand.
                    let argument = loan.argument();
                    let Some(ty) = self.checker.typed.expression_type(argument) else {
                        return false;
                    };
                    let Some(contracts) = self.checker.contracts_by_call.get(&loan.call()) else {
                        return false;
                    };
                    let mut matching = contracts
                        .iter()
                        .filter(|contract| contract.argument() == argument);
                    let Some(contract) = matching.next() else {
                        return false;
                    };
                    if matching.next().is_some() || contract.parameter_type() != ty {
                        return false;
                    }
                    return kind == LoanKind::Shared
                        && (operand == argument.expression()
                            || !control_transfer
                                && self
                                    .checker
                                    .typed
                                    .expression_type(self.checker.unit_expression(operand))
                                    == Some(ty))
                        && matches!(loan.target(), UnitLoanTarget::Temporary(owner) if *owner == argument)
                        && self.checker.typed.expression_category(argument)
                            == Some(ExpressionCategory::Temporary)
                        && self.checker.typed.copyability(ty) == Copyability::Copyable
                        && matches!(
                            self.checker.typed.types().get(ty),
                            Some(UnitTypeKind::Builtin(
                                BuiltinType::Int | BuiltinType::Boolean
                            ))
                        );
                }
                Expression::String { .. } => {
                    // The argument token is registered only after every interpolation
                    // completed. It borrows the outer String, not any interpolation input.
                    return kind == LoanKind::Shared
                        && self.is_move_only_temporary(loan.argument().expression())
                        && matches!(loan.target(), UnitLoanTarget::Temporary(owner) if *owner == loan.argument());
                }
                _ => return false,
            }
        }
    }

    /// 全部 operands 已完成且 call 正常返回后，退休当前 call 的实际 pending token。
    /// 提前退出仍由既有 depth-aware unwind 发布同一种 EndCallLoan action。
    pub(super) fn finish_direct_call_loans(&mut self, call: ExpressionId, state: &mut ValueState) {
        let concat_prefix = self.concat_prefix_normal_ends(call, state);
        let signed_driver = self.signed_driver_normal_end(call, state);
        for index in (0..state.pending_loans.len()).rev() {
            let Action::EndCallLoan(loan) = &state.pending_loans[index].0 else {
                continue;
            };
            if loan.call() != self.checker.unit_expression(call) {
                continue;
            }
            // Legacy admission and its publication keep their original path.
            let ordinary = self.observes_call_loan(loan, LoanKind::Shared, false)
                || signed_driver.as_ref() == Some(loan)
                || concat_prefix
                    .as_ref()
                    .is_some_and(|loans| loans.contains(loan));
            let projected_print = !ordinary && self.observes_projected_map_print(loan, state);
            if !ordinary && !projected_print {
                continue;
            }
            if self.observes_owned_result_argument_return(loan)
                == Some(OwnedResultTemporaryKind::ScalarString)
            {
                let mut temporaries = state
                    .pending_temporaries
                    .iter()
                    .filter(|pending| pending.control == call);
                if !temporaries.next().is_some_and(|pending| {
                    pending.holds_borrowed_temporary(call, loan.argument().expression())
                }) || temporaries.next().is_some()
                {
                    continue;
                }
            }
            let named_print_root = self.named_string_print_root(loan);
            if let Some(root) = named_print_root
                && (state.position(root).is_none()
                    || !self.is_asap_owner(root, state)
                    || (self.liveness.expression_after[call.index()].contains(&root)
                        && !self.retained_held_loop_print(loan, root, state)))
            {
                continue;
            }
            let super::model::PendingLoan(action, _, acquisition) =
                state.pending_loans.remove(index);
            #[cfg(test)]
            super::cb_retained_map_raw::drain(
                self,
                self.checker.unit_expression(call),
                super::cb_retained_map_raw::DrainPath::Direct,
                &action,
            );
            if let Action::EndCallLoan(loan) = &action {
                self.observe_alias_view_end(PlannerDropPoint::CallReturn(call), loan);
                #[cfg(test)]
                if let Some(probe) = &mut self.origin_probe {
                    use super::owner_transport::origin_probe::Event;
                    // The normal cleanup can now publish this exact End, but
                    // the named print is still a pending-operand retirement
                    // in the owner-transport trace, not an ordinary DirectCall.
                    probe.push(if named_print_root.is_some() {
                        Event::PendingBorrowRemoved {
                            loan: loan.clone(),
                            call: loan.call(),
                        }
                    } else {
                        Event::DirectBorrowEnded {
                            loan: loan.clone(),
                            point: PlannerDropPoint::CallReturn(call)
                                .into_unit(self.checker.source_unit),
                        }
                    });
                }
                self.iteration_actions.observe_multi_auxiliary_return(
                    loan,
                    acquisition.as_ref(),
                    &state.values,
                    &state.borrow_bindings,
                    &state.borrow_binding_transports,
                );
                self.iteration_actions.observe_later_auxiliary_return(
                    loan,
                    acquisition.as_ref(),
                    &state.values,
                    &state.borrow_bindings,
                    &state.borrow_binding_transports,
                );
            }
            if let Action::EndCallLoan(loan) = &action {
                let _ =
                    self.partial_resource
                        .record_resource_observation(self.checker, loan, state);
            }
            match action {
                Action::EndCallLoan(loan) if projected_print => {
                    self.iteration_actions.push_projected_print_end(loan);
                }
                action => self
                    .iteration_actions
                    .push((PlannerDropPoint::CallReturn(call), action)),
            }
        }
    }

    fn names_singleton(&self, source: UnitExpressionId) -> bool {
        if source.source_unit() != self.checker.source_unit {
            return false;
        }
        let mut expression = source.expression();
        while let Ok(node) = self.checker.parsed.ast().expressions().get(expression) {
            match node.payload() {
                Expression::Group { expression: inner } => expression = *inner,
                Expression::Name => {
                    return self
                        .checker
                        .reference_symbol(node.span())
                        .and_then(|symbol| self.checker.symbol_kind(symbol))
                        == Some(SymbolKind::ObjectValue);
                }
                Expression::Member {
                    name_span,
                    safe: false,
                    ..
                } => {
                    return self
                        .checker
                        .reference_symbol(*name_span)
                        .and_then(|symbol| self.checker.symbol_kind(symbol))
                        == Some(SymbolKind::ObjectValue);
                }
                _ => return false,
            }
        }
        false
    }

    pub(super) fn is_named_singleton_prefix(
        &self,
        call: &UnitCallDescriptor,
        expression: UnitExpressionId,
    ) -> bool {
        call.receiver().is_some_and(|receiver| {
            matches!(call.target(), UnitCallTarget::Symbol(_))
                && receiver.mode() == ParameterMode::Borrow
                // The observed exit may be one arm of a call that dispatches on another.
                && self.checker.call_dispatch.contains_key(&expression)
                && self.is_stateless_object_type(receiver.ty())
                && matches!(receiver.origin(), UnitCallReceiverOrigin::Expression(source)
                    if self.names_singleton(source))
        })
    }

    fn singleton_temporary_argument(&self, loan: &UnitLoanFact) -> bool {
        let argument = loan.argument();
        if argument.source_unit() != self.checker.source_unit {
            return false;
        }
        let owner = self
            .checker
            .constant_temporary_origin(argument.expression())
            .map_or(argument, |(owner, _)| owner);
        let types = self.checker.typed.types();
        let kind = self
            .checker
            .typed
            .expression_type(argument)
            .and_then(|ty| types.get(ty));
        let handle = match kind {
            Some(UnitTypeKind::Nullable(inner)) => types.get(*inner),
            _ => kind,
        };
        let supported = matches!(
            kind,
            Some(
                UnitTypeKind::Builtin(BuiltinType::String)
                    | UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::Array
                            | IntrinsicTypeConstructor::List
                            | IntrinsicTypeConstructor::MutableList,
                        ..
                    }
            )
        ) || matches!(
            handle,
            Some(UnitTypeKind::Intrinsic {
                constructor: IntrinsicTypeConstructor::Box
                    | IntrinsicTypeConstructor::Rc
                    | IntrinsicTypeConstructor::Map
                    | IntrinsicTypeConstructor::MutableMap,
                ..
            })
        );
        supported
            && loan.target() == &UnitLoanTarget::Temporary(owner)
            && self.is_move_only_temporary(argument.expression())
            && self
                .direct_call_for_loan(loan, LoanKind::Shared)
                .is_some_and(|call| self.is_named_singleton_prefix(call, loan.call()))
    }

    fn class_result_argument(&self, loan: &UnitLoanFact) -> bool {
        let argument = loan.argument();
        let Some(call) = self.direct_call_for_loan(loan, LoanKind::Shared) else {
            return false;
        };
        if !self.is_move_only_temporary(argument.expression())
            || loan.target() != &UnitLoanTarget::Temporary(argument)
        {
            return false;
        }
        let singleton_prefix = self.is_named_singleton_prefix(call, loan.call());
        if call.receiver().is_some() && !singleton_prefix {
            return false;
        }
        let mut operand = argument.expression();
        loop {
            let Ok(node) = self.checker.parsed.ast().expressions().get(operand) else {
                return false;
            };
            match node.payload() {
                Expression::Group { expression } => operand = *expression,
                Expression::Call { .. } => break,
                _ => return false,
            }
        }
        let typed = self.checker.typed;
        let operand = self.checker.unit_expression(operand);
        let result_type = if let Some(producer) = typed.call(operand).filter(|producer| {
            matches!(
                producer.target(),
                UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
            ) && producer.result_source() == CallableResultSource::Owned
        }) {
            producer.return_type()
        } else if singleton_prefix
            && let Some(construction) = self.checker.construction_descriptors.get(&operand)
        {
            construction.result_type()
        } else {
            return false;
        };
        let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(result_type) else {
            return false;
        };
        typed
            .signatures()
            .declaration(*declaration)
            .and_then(|sig| sig.nominal())
            .is_some_and(|nominal| nominal.kind() == NominalKind::Class)
    }

    /// Project the call contracts from the same ordered cleanup actions.
    pub(super) fn direct_call_unwinds(
        &self,
    ) -> (Vec<UnitDirectCallLoanEndFact>, TemporaryArgumentUnwinds) {
        self.collect_direct_call_ends(true)
    }

    #[cfg(test)]
    pub(super) fn direct_call_loan_ends(&self) -> Vec<UnitDirectCallLoanEndFact> {
        self.collect_direct_call_ends(false).0
    }

    /// Only actual unwind actions qualify; never infer execution from descriptors.
    pub(super) fn exclusive_call_prefix_ends(
        &self,
    ) -> Vec<crate::ownership_checking::UnitExclusiveCallPrefixEndFact> {
        let mut preceding_drops = BTreeMap::new();
        let mut preceding_call_loan_ends = BTreeMap::<_, usize>::new();
        let mut ends = Vec::new();
        for (point, action) in self.iteration_actions.iter() {
            let PlannerDropPoint::ControlTransfer(transfer) = point else {
                continue;
            };
            if !self
                .checker
                .parsed
                .ast()
                .expressions()
                .get(*transfer)
                .is_ok_and(|node| {
                    matches!(
                        node.payload(),
                        Expression::Return { .. }
                            | Expression::Break { .. }
                            | Expression::Continue { .. }
                    )
                })
            {
                continue;
            }
            let count = preceding_drops.entry(transfer.index()).or_insert(0);
            match action {
                Action::Drop(_) => *count += 1,
                Action::EndCallLoan(loan) => {
                    // Count every actual end before filtering to the Exclusive slice.
                    let loan_count = preceding_call_loan_ends
                        .entry(transfer.index())
                        .or_default();
                    if self.observes_call_loan(loan, LoanKind::Exclusive, false) {
                        ends.push(crate::ownership_checking::UnitExclusiveCallPrefixEndFact {
                            loan: loan.clone(),
                            point: point.into_unit(self.checker.source_unit),
                            preceding_drops: *count,
                            preceding_call_loan_ends: *loan_count,
                        });
                    }
                    *loan_count += 1;
                }
                _ => {}
            }
        }
        ends
    }
}
