use super::*;

#[derive(Clone, Debug)]
pub(in crate::ssa::refine::build) enum Receiver {
    Ready {
        operand: Slot,
        loans: Vec<Slot>,
    },
    Reserved(OwnerRef),
    /// 与同一容器的元素实参一起借出的接收者。
    Lent(Vec<OwnerLoan>),
    /// 容器元素 `g[i]`：下标先于实参求值，实参就绪后才独占元素。
    ReservedElement {
        element: ExpressionId,
        address: (ElementPath, Vec<Slot>),
    },
    ReservedInline {
        place: Slot,
        target: SsaTypeId,
        writeback: super::super::inout::Writeback,
    },
}

/// 调用期间实际使用的接收者，以及归还借用后要做的写回。
pub(in crate::ssa::refine::build) struct ActiveReceiver {
    pub(in crate::ssa::refine::build) operand: Slot,
    pub(in crate::ssa::refine::build) loans: Vec<Slot>,
    /// 沿字段或下标逐层取得的借用，须在 `loans` 之后逆序归还。
    pub(in crate::ssa::refine::build) chain: Vec<OwnerLoan>,
    pub(in crate::ssa::refine::build) writeback: Option<super::super::inout::Writeback>,
    pub(in crate::ssa::refine::build) narrowed: Option<MutationOwner>,
}

impl ActiveReceiver {
    /// 从根逐层独占借用到接收者；末个借用即接收者。
    fn chain(chain: Vec<OwnerLoan>, span: Span) -> Result<Self, LoweringError> {
        let operand = chain
            .last()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
            .loan;
        Ok(Self {
            operand,
            loans: Vec::new(),
            chain,
            writeback: None,
            narrowed: None,
        })
    }
}

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn receiver_before_arguments(
        &mut self,
        call: UnitExpressionId,
        descriptor: &UnitCallDescriptor,
        receiver_reads: &mut Vec<ExpressionId>,
        span: Span,
    ) -> Result<Option<Receiver>, LoweringError> {
        let Some(receiver) = descriptor.receiver() else {
            return Ok(None);
        };
        if let Some(proof) = self.inputs.map_receiver_result(call, descriptor) {
            let Some((operand, mut loans)) = self.lower_map_receiver_operand(
                proof.map,
                proof.source,
                self.span(proof.inner.expression()),
            )?
            else {
                return Err(error(LoweringErrorKind::MissingFact, span));
            };
            let target = self.ssa_type(self.c(receiver.ty()), span)?;
            if self.body.slots[operand.0]
                != (EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                })
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            self.body
                .receiver_plans
                .enter(call, Some(&proof.receiver), &self.bindings, span)?;
            loans.push(operand);
            return Ok(Some(Receiver::Ready { operand, loans }));
        }
        if self.inputs.map_receiver_requires_proof(receiver.origin()) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        if let Some(proof) = self
            .inputs
            .receiver_scalar_return(call)
            .or_else(|| self.inputs.receiver_normal_member_borrow(call))
        {
            let parent = self
                .borrowed
                .get(&proof.root)
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let target = self.ssa_type(self.c(receiver.ty()), span)?;
            let shared = EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            };
            if self.body.slots[parent.0] != shared {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            let receiver = proof.receiver;
            self.body
                .receiver_plans
                .enter(call, Some(receiver), &self.bindings, span)?;
            let child = self.value(
                ROp::SharedReborrow { source: parent },
                shared,
                receiver.begin_span(),
            )?;
            return Ok(Some(Receiver::Ready {
                operand: child,
                loans: vec![child],
            }));
        }
        if self.inputs.requires_exact_member_entry_scalar(call) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        if self
            .inputs
            .single_receiver_facts
            .map_or_else(
                || self.inputs.owned.conditional_receiver_delivery(call),
                |index| index.conditional_delivery(self.inputs.owned, call),
            )
            .is_some()
        {
            let receiver_ty = self.c(receiver.ty());
            let operand = self.this_value_of(receiver_ty, span)?;
            if self.move_only(receiver_ty) {
                self.deliver_this();
            }
            return Ok(Some(Receiver::Ready {
                operand,
                loans: Vec::new(),
            }));
        }
        let owner = match receiver.origin() {
            UnitCallReceiverOrigin::Expression(expression) => {
                if expression.source_unit() != self.inputs.source_unit {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
                OwnerRef::Expression(expression.expression())
            }
            UnitCallReceiverOrigin::ImplicitThis(declaration) => OwnerRef::This(declaration),
        };
        Ok(Some(match receiver.mode() {
            ParameterMode::Borrow => {
                // Match the authenticated route lookup, including its first-row rule.
                // Thunks without the shared index still need just one lookup.
                let fact = match self.inputs.single_receiver_facts {
                    Some(index) => index.receiver(self.inputs.owned, call),
                    None => self.inputs.owned.receiver_fact(call),
                };
                self.body
                    .receiver_plans
                    .enter(call, fact, &self.bindings, span)?;
                let begin_span = fact.map(|fact| fact.begin_span()).unwrap_or(span);
                let mut loans = Vec::new();
                let mut operand = if let OwnerRef::Expression(expression) = owner
                    && self.move_only(self.c(receiver.ty()))
                    && (fact.is_some_and(|fact| {
                        self.inputs
                            .shared_result_display_field(descriptor, fact)
                            .is_some()
                            || self
                                .inputs
                                .shared_value_field_display_receiver(descriptor, fact)
                                .is_some()
                    }) || self.is_class_field_receiver(expression, receiver.ty())?)
                {
                    let (loan, created, reads) = self
                        .borrowed_string_field_loan(expression, self.c(receiver.ty()), begin_span)?
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, begin_span))?;
                    loans = created;
                    receiver_reads.extend(reads);
                    loan
                } else if let Some((indexed, root, container)) = fact
                    .and_then(|fact| self.inputs.indexed_member_receiver(descriptor, fact))
                    .filter(|(_, root, _)| !self.borrowed.contains_key(root))
                {
                    // This receiver must use the SSA owner of the exact checked local List.
                    let target = self.ssa_type(container, begin_span)?;
                    if self
                        .bindings
                        .get(&root)
                        .is_none_or(|slot| self.body.slots[slot.0] != EntityType::Value(target))
                    {
                        return Err(error(LoweringErrorKind::MissingFact, begin_span));
                    }
                    let (loan, created, reads) = self
                        .borrowed_container_element_loan(
                            indexed.expression(),
                            self.c(receiver.ty()),
                            begin_span,
                        )?
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, begin_span))?;
                    loans = created;
                    // The normal member path already retires the receiver expression once.
                    receiver_reads.extend(
                        reads
                            .into_iter()
                            .filter(|read| *read != indexed.expression()),
                    );
                    loan
                } else if let OwnerRef::Expression(expression) = owner
                    && self.move_only(self.c(receiver.ty()))
                    && self
                        .inputs
                        .borrowed_element(self.unit(self.ungrouped_expr(expression)?))
                        .is_some()
                {
                    let (loan, created, reads) = self
                        .borrowed_container_element_loan(
                            expression,
                            self.c(receiver.ty()),
                            begin_span,
                        )?
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, begin_span))?;
                    loans = created;
                    // 接收者表达式自身的清理由普通成员调用路径执行一次。
                    receiver_reads.extend(reads.into_iter().filter(|read| *read != expression));
                    loan
                } else if let OwnerRef::Expression(expression) = owner
                    && let Some((loan, created, reads)) = self.borrowed_rc_payload_loan(
                        expression,
                        self.c(receiver.ty()),
                        begin_span,
                    )?
                {
                    // `rc.value.method()` 与 `rc.value` 作 Borrow 实参一样，借用载荷而不移出。
                    loans = created;
                    receiver_reads.extend(reads);
                    loan
                } else if let OwnerRef::Expression(expression) = owner
                    && let Some(access) = self.box_value_access(expression)
                    && access.payload == self.c(receiver.ty())
                {
                    // `box.value.method()` 与 `box.value` 作 Borrow 实参一样，借用载荷而不移出。
                    let (loan, created, reads) = self.box_value_call_loan(access, begin_span)?;
                    loans = created;
                    receiver_reads.extend(reads);
                    loan
                } else {
                    let loan = self.owner_loan(owner, LoanKind::Shared, begin_span)?;
                    let loan = self.shared_operand(loan, begin_span)?;
                    if loan.scoped {
                        loans.push(loan.loan);
                    }
                    loan.loan
                };
                if let Some(site) = self
                    .inputs
                    .source_plan
                    .call_site(self.inputs.source_token, call)
                {
                    operand = self.project_delegated_receiver(
                        operand,
                        site.delegation(),
                        &mut loans,
                        begin_span,
                    )?;
                }
                Receiver::Ready { operand, loans }
            }
            ParameterMode::Value => {
                let receiver_ty = self.c(receiver.ty());
                let operand = match owner {
                    OwnerRef::Expression(expression)
                        if let Some((symbol, inner)) =
                            crate::ssa::refine::nullable_local_take::source(
                                self.inputs,
                                expression,
                                receiver_ty,
                            ) =>
                    {
                        self.take_nullable_local_initializer(expression, symbol, inner)?
                    }
                    OwnerRef::Expression(expression) => {
                        let slot = self
                            .required(expression)?
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                        if self.move_only(receiver_ty) {
                            self.deliver(expression);
                            slot
                        } else {
                            self.snapshot_binding_if_name(expression, slot)?
                        }
                    }
                    OwnerRef::This(_) => {
                        let slot = self.this_value_of(receiver_ty, span)?;
                        if self.move_only(receiver_ty) {
                            self.deliver_this();
                        }
                        slot
                    }
                };
                Receiver::Ready {
                    operand,
                    loans: Vec::new(),
                }
            }
            ParameterMode::Inout => {
                let receiver_ty = self.c(receiver.ty());
                if let OwnerRef::Expression(element) = owner
                    && self.inputs.element_path(element).is_some()
                {
                    // 准入已要求下标正常完成。
                    let Some(ReceiverAddress(Some(address))) =
                        self.receiver_address(element, span)?
                    else {
                        return Err(error(LoweringErrorKind::InvalidModel, span));
                    };
                    return Ok(Some(Receiver::ReservedElement { element, address }));
                }
                if (self.is_value_class(receiver_ty) || self.is_enum(receiver_ty))
                    && let OwnerRef::Expression(mut expression) = owner
                {
                    while let (Expression::Group { expression: inner }, _) =
                        self.node(expression)?
                    {
                        expression = inner;
                    }
                    let (payload, expr_span) = self.node(expression)?;
                    if matches!(payload, Expression::Name) {
                        let symbol = self.reference(expr_span)?;
                        if let Some(&owner_slot) = self.bindings.get(&symbol) {
                            let EntityType::Value(target) = self.body.slots[owner_slot.0] else {
                                return Err(error(LoweringErrorKind::InvalidModel, span));
                            };
                            let place = self.value(
                                ROp::RootPlace { owner: owner_slot },
                                EntityType::Place(target),
                                expr_span,
                            )?;
                            return Ok(Some(Receiver::ReservedInline {
                                place,
                                target,
                                writeback: super::super::inout::Writeback::new(
                                    symbol,
                                    place,
                                    self.move_only(receiver_ty),
                                    span,
                                ),
                            }));
                        }
                    }
                }
                Receiver::Reserved(owner)
            }
        }))
    }

    pub(in crate::ssa::refine::build) fn project_delegated_receiver(
        &mut self,
        mut operand: Slot,
        routes: &[crate::ssa::unit_plan::UnitDelegatedCallRoute],
        loans: &mut Vec<Slot>,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        for route in routes {
            let field = self
                .types
                .field_indices
                .get(&(route.outer_receiver(), route.field()))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let target = self.ssa_type(route.delegate_receiver(), span)?;
            operand = self.value(
                ROp::SharedHeapFieldLoan {
                    base: operand,
                    field,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                span,
            )?;
            loans.push(operand);
        }
        Ok(operand)
    }

    pub(in crate::ssa::refine::build) fn receiver_at_call(
        &mut self,
        receiver: Receiver,
        span: Span,
    ) -> Result<ActiveReceiver, LoweringError> {
        match receiver {
            Receiver::Ready { operand, loans } => Ok(ActiveReceiver {
                operand,
                loans,
                chain: Vec::new(),
                writeback: None,
                narrowed: None,
            }),
            Receiver::ReservedElement { address, .. } => {
                let chain = self.receiver_loans(&address, LoanKind::Exclusive, span)?;
                ActiveReceiver::chain(chain, span)
            }
            Receiver::Lent(chain) => ActiveReceiver::chain(chain, span),
            Receiver::Reserved(owner) => {
                if let OwnerRef::Expression(expression) = owner
                    && self.field_projection(expression).is_some()
                {
                    let chain = self.field_owner_loans(expression, span)?;
                    return ActiveReceiver::chain(chain, span);
                }
                let loan = self.owner_loan(owner, LoanKind::Exclusive, span)?;
                let mut loans = Vec::new();
                if loan.scoped {
                    loans.push(loan.loan);
                }
                Ok(ActiveReceiver {
                    operand: loan.loan,
                    loans,
                    chain: Vec::new(),
                    writeback: None,
                    narrowed: loan.narrowed,
                })
            }
            Receiver::ReservedInline {
                place,
                target,
                writeback,
            } => {
                let loan = self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Exclusive,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target,
                    },
                    span,
                )?;
                Ok(ActiveReceiver {
                    operand: loan,
                    loans: vec![loan],
                    chain: Vec::new(),
                    writeback: Some(writeback),
                    narrowed: None,
                })
            }
        }
    }
}
