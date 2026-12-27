//! 应用已选定的调用实参所有权合同。
use super::*;

impl Checker<'_> {
    pub(super) fn copy_to_nullable_borrow(
        &self,
        contract: UnitCallArgumentOwnershipContract,
    ) -> bool {
        contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan
            && contract.category() == ExpressionCategory::Place
            && self
                .typed
                .expression_type(contract.argument())
                .is_some_and(|ty| {
                    self.typed.copyability(ty) == crate::type_checking::Copyability::Copyable
                })
            && self.borrow_needs_nullable_conversion(
                contract.argument().expression(),
                contract.parameter_type(),
            )
    }

    pub(super) fn apply_contract(
        &mut self,
        contract: UnitCallArgumentOwnershipContract,
        copy_to_nullable: bool,
        state: &mut State,
    ) -> Result<(), OwnershipCheckingError> {
        self.apply_contract_with_member_child(contract, copy_to_nullable, state, None)
    }

    pub(super) fn apply_contract_with_member_child(
        &mut self,
        contract: UnitCallArgumentOwnershipContract,
        copy_to_nullable: bool,
        state: &mut State,
        staged: Option<&super::borrow_call_use::StagedBorrowCallUse>,
    ) -> Result<(), OwnershipCheckingError> {
        self.apply_contract_with_pending_borrow(contract, copy_to_nullable, state, staged, None)
    }

    pub(super) fn apply_contract_with_range_member(
        &mut self,
        contract: UnitCallArgumentOwnershipContract,
        copy_to_nullable: bool,
        state: &mut State,
        member: &super::range_construction::PendingRangeMember,
    ) -> Result<(), OwnershipCheckingError> {
        self.apply_contract_with_pending_borrow(
            contract,
            copy_to_nullable,
            state,
            None,
            Some(member),
        )
    }

    fn apply_contract_with_pending_borrow(
        &mut self,
        contract: UnitCallArgumentOwnershipContract,
        copy_to_nullable: bool,
        state: &mut State,
        staged: Option<&super::borrow_call_use::StagedBorrowCallUse>,
        range: Option<&super::range_construction::PendingRangeMember>,
    ) -> Result<(), OwnershipCheckingError> {
        let pending_range = if let Some(range) = range {
            let valid = (!copy_to_nullable)
                .then(|| range.live_root(self, contract, state))
                .flatten();
            let Some(root) = valid else {
                return self.emit_borrow_binding_diagnostic(
                    codes::UNSUPPORTED_BORROW_FLOW,
                    "paired Range argument has no exact live source transport",
                    contract.argument_span(),
                );
            };
            Some(root)
        } else {
            None
        };
        let member_child = if let Some(staged) = staged {
            if contract.kind() != UnitCallArgumentOwnershipKind::SharedLoan || copy_to_nullable {
                return Err(OwnershipCheckingError::InvalidUnitArgumentType {
                    source_unit: contract.call().source_unit().index(),
                    expression: contract.argument().expression().index(),
                });
            }
            Some(
                staged
                    .member_child_use(contract.call(), contract.argument())
                    .ok_or(OwnershipCheckingError::InvalidUnitArgumentType {
                        source_unit: contract.call().source_unit().index(),
                        expression: contract.argument().expression().index(),
                    })?,
            )
        } else {
            None
        };
        match contract.kind() {
            UnitCallArgumentOwnershipKind::Value => {
                let Some((kind, source)) = self.value_delivery(contract, state)? else {
                    return Ok(());
                };
                let delivery = UnitValueDeliveryFact::new(
                    contract.call(),
                    contract.argument(),
                    source,
                    kind,
                    contract.argument_span(),
                    contract.parameter_span(),
                );
                if let Some(scope) = self.active_same_backing_scope() {
                    scope.checked_delivery(&delivery);
                }
                self.value_deliveries.push(delivery);
                self.record_nullable_when_delivery(contract, state)?;
            }
            UnitCallArgumentOwnershipKind::SharedLoan
            | UnitCallArgumentOwnershipKind::ExclusiveLoan => {
                let kind = if contract.kind() == UnitCallArgumentOwnershipKind::SharedLoan {
                    LoanKind::Shared
                } else {
                    LoanKind::Exclusive
                };
                if kind == LoanKind::Exclusive
                    && !self.is_mutable_place(contract.argument().expression())?
                {
                    let mut diagnostic = Diagnostic::new(
                        self.sources,
                        Severity::Error,
                        self.codes.immutable_inout,
                        "inout argument is not a mutable place",
                        contract.loan_begin_span(),
                    )?;
                    if let Some(place) = self.place(contract.argument().expression())? {
                        diagnostic.add_label(
                            self.sources,
                            self.symbol_span(place.root())?,
                            "immutable binding declared here",
                        )?;
                    }
                    add_parameter_label(self.sources, &mut diagnostic, contract.parameter_span())?;
                    self.diagnostics.push(diagnostic);
                    return Ok(());
                }
                if kind == LoanKind::Exclusive
                    && self.is_element_field_projection(contract.argument().expression())?
                {
                    // 独占借用只记录元素，后端尚不能把它收窄到字段（SPEC-1380）。
                    return self.emit_borrow_binding_diagnostic(
                        crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                        "passing a field of a container element as inout is not yet supported",
                        contract.argument_span(),
                    );
                }
                let borrow_use = (kind == LoanKind::Shared)
                    .then(|| {
                        member_child.or_else(|| {
                            self.borrow_call_use(
                                contract.call().expression(),
                                contract.argument().expression(),
                            )
                        })
                    })
                    .flatten();
                let copied_borrow = borrow_use.is_some_and(|fact| {
                    fact.end_point()
                        == crate::ownership_checking::UnitDropPoint::AfterExpression(
                            contract.argument(),
                        )
                });
                let range_root = pending_range.or_else(|| {
                    (kind == LoanKind::Shared)
                        .then(|| {
                            borrow_use
                                .filter(|_| !copied_borrow)
                                .map(|fact| fact.origin().clone())
                                .or_else(|| {
                                    self.inline_range
                                        .as_ref()
                                        .filter(|scope| {
                                            scope.carrier == contract.call().expression()
                                                && scope.producer
                                                    == contract.argument().expression()
                                        })
                                        .and_then(|scope| scope.loan.as_ref())
                                        .map(|loan| loan.target.clone())
                                })
                                .or_else(|| {
                                    crate::ownership_checking::borrow_result::borrow_result_call(
                                        self.parsed,
                                        contract.argument().expression(),
                                        |actual| self.range_use(actual).is_some(),
                                    )
                                    .and_then(|actual| self.range_use(actual))
                                    .map(|fact| fact.origin().clone())
                                })
                        })
                        .flatten()
                });
                let range_root = range_root.or_else(|| {
                    (kind == LoanKind::Shared)
                        .then(|| {
                            super::inline_range_custody::nested_range_binding::transport_root(
                                self,
                                state,
                                contract.call(),
                                contract.argument(),
                            )
                        })
                        .flatten()
                });
                let range_root = range_root.or_else(|| {
                    self.member_entry_scalar_place(contract, state)
                        .map(UnitLoanTarget::Place)
                });
                let target = if let Some(target) = range_root {
                    if let UnitLoanTarget::Place(place) = &target {
                        if !self.access_place(
                            place,
                            AccessKind::SharedLoan,
                            contract.loan_begin_span(),
                            contract.parameter_span(),
                            state,
                        )? {
                            return Ok(());
                        }
                        state.loans.push(ActiveLoan {
                            owner: ActiveLoanOwner::Call(contract.call()),
                            target: ActiveLoanTarget::Place(place.clone()),
                            kind,
                            reserved: false,
                            origin: contract.loan_begin_span(),
                        });
                    }
                    target
                } else if copy_to_nullable || copied_borrow {
                    // The operand has already been read. The shared loan is of the wrapper.
                    UnitLoanTarget::Temporary(contract.argument())
                } else {
                    match contract.category() {
                        ExpressionCategory::Temporary => {
                            if kind == LoanKind::Exclusive {
                                return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                                    source_unit: contract.argument().source_unit().index(),
                                    expression: contract.argument().expression().index(),
                                });
                            }
                            UnitLoanTarget::Temporary(
                                self.constant_temporary_origin(contract.argument().expression())
                                    .map_or(contract.argument(), |(owner, _)| owner),
                            )
                        }
                        ExpressionCategory::Place => {
                            if self.expression_is_this(contract.argument().expression())? {
                                let Some(target) =
                                    self.apply_this_argument_loan(contract, kind, state)?
                                else {
                                    return Ok(());
                                };
                                target
                            } else if let Some(place) =
                                self.loan_place(contract.argument().expression())?
                            {
                                let access = if kind == LoanKind::Shared {
                                    AccessKind::SharedLoan
                                } else {
                                    AccessKind::ExclusiveLoan
                                };
                                if !self.access_place(
                                    &place,
                                    access,
                                    contract.loan_begin_span(),
                                    contract.parameter_span(),
                                    state,
                                )? {
                                    return Ok(());
                                }
                                let place = self.canonical_borrow_place(&place, state);
                                state.loans.push(ActiveLoan {
                                    owner: ActiveLoanOwner::Call(contract.call()),
                                    target: ActiveLoanTarget::Place(place.clone()),
                                    kind,
                                    reserved: false,
                                    origin: contract.loan_begin_span(),
                                });
                                #[cfg(test)]
                                if kind == LoanKind::Exclusive {
                                    super::borrow_call_use::copy_test_observation::exclusive_inserted(
                                        state.loans.last().unwrap(),
                                        contract.argument(),
                                    );
                                }
                                UnitLoanTarget::Place(place)
                            } else if kind == LoanKind::Shared
                                && let Some(owner) =
                                    self.temporary_field_owner(contract.argument().expression())?
                            {
                                UnitLoanTarget::Temporary(owner)
                            } else if let Some(owner) =
                                self.temporary_projection_owner(contract.argument().expression())?
                            {
                                UnitLoanTarget::Temporary(owner)
                            } else if self
                                .is_element_field_projection(contract.argument().expression())?
                            {
                                // The place model has no field step after an index, so
                                // this loan has no proven origin yet (SPEC-0961).
                                return self.emit_borrow_binding_diagnostic(
                                    crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                                    "borrowing a field of a container element is not yet supported",
                                    contract.argument_span(),
                                );
                            } else {
                                return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                                    source_unit: contract.argument().source_unit().index(),
                                    expression: contract.argument().expression().index(),
                                });
                            }
                        }
                    }
                };
                self.push_loan(UnitLoanFact::new(
                    contract.call(),
                    contract.argument(),
                    target,
                    kind,
                    contract.loan_begin_span(),
                    contract.call_span(),
                    contract.parameter_span(),
                ))?;
                self.record_nullable_when_loan(contract, state)?;
            }
        }
        Ok(())
    }
}
