//! Borrowed String, MoveOnly, and field-projection call-argument loan lowering.
use super::*;

impl Builder<'_, '_> {
    pub(in crate::ssa::refine::build) fn borrowed_box_call_loan(
        &mut self,
        call: UnitExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        let Some((field, box_type, receiver)) =
            self.inputs
                .borrowed_box_operand(call, self.unit(argument), parameter)
        else {
            return Ok(None);
        };
        let (parent, proof) = self.borrowed_case_loan(field, span)?;
        let owner = self.ssa_type(box_type, span)?;
        let target = self.ssa_type(parameter, span)?;
        if self.types.heap_payloads.get(&owner) != Some(&target) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let shared = |target| EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        };
        let handle = self.value(
            ROp::SharedFieldLoan {
                base: parent,
                field: field.index,
            },
            shared(owner),
            span,
        )?;
        let payload = self.value(
            ROp::SharedPayloadLoan {
                source: handle,
                boxed: true,
            },
            shared(target),
            span,
        )?;
        // Close these two child loans in reverse creation order; the arm loan
        // remains live until its lexical scope exits.
        Ok(Some((
            payload,
            proof.into_iter().chain([handle, payload]).collect(),
            vec![receiver.expression()],
        )))
    }

    /// A binary read of an Inout String lends a shared child only until both
    /// operands have been consumed. The enclosing exclusive loan stays live.
    pub(in crate::ssa::refine::build) fn binary_string_loan(
        &mut self,
        binary: ExpressionId,
        operand: ExpressionId,
    ) -> Result<Option<Slot>, LoweringError> {
        let Some(loan) = self.borrowed_string_loan(operand)? else {
            return Ok(None);
        };
        if matches!(
            self.body.slots[loan.0],
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                ..
            }
        ) {
            let child = self
                .reborrow_call_argument(binary, operand, self.expression_type(operand)?)?
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, self.span(operand)))?;
            self.pending_call_loans.push(child);
            return Ok(Some(child));
        }
        Ok(Some(loan))
    }

    /// A Borrow String parameter or capture read through its shared loan in `==`, `!=`, `+`.
    pub(in crate::ssa::refine::build) fn borrowed_string_loan(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<Slot>, LoweringError> {
        let mut root = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        let (Expression::Name | Expression::This, span) = self.node(root)? else {
            return Ok(None);
        };
        let id = self.unit(root);
        if self.inputs.typed.non_null_use(id).is_some()
            || self
                .inputs
                .constant_owned
                .is_some_and(|owned| owned.materialization_at(id).is_some())
        {
            return Ok(None);
        }
        let Some(&symbol) = self.inputs.references.get(&(span.start(), span.end())) else {
            return Ok(None);
        };
        let is_string = matches!(
            self.symbol_type(symbol)
                .and_then(|ty| self.inputs.typed.types().get(ty)),
            Some(UnitTypeKind::Builtin(BuiltinType::String))
        );
        Ok(is_string
            .then(|| self.borrowed.get(&symbol).copied())
            .flatten())
    }

    /// Ensures a borrowed String loan is `LoanKind::Shared`, reborrowing an
    /// `inout` (`Exclusive`) loan when needed. Returns `(shared_loan, scoped_child)`.
    pub(in crate::ssa::refine::build) fn shared_borrowed_string_loan(
        &mut self,
        expression: ExpressionId,
    ) -> Result<Option<(Slot, Option<Slot>)>, LoweringError> {
        let Some(loan) = self.borrowed_string_loan(expression)? else {
            return Ok(None);
        };
        if let EntityType::Loan {
            kind: LoanKind::Exclusive,
            target,
        } = self.body.slots[loan.0]
        {
            let shared = self.value(
                ROp::SharedReborrow { source: loan },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                self.span(expression),
            )?;
            return Ok(Some((shared, Some(shared))));
        }
        Ok(Some((loan, None)))
    }

    /// A MoveOnly Borrow parameter/capture or Map iteration component lent directly to a Borrow call parameter.
    pub(in crate::ssa::refine::build) fn borrowed_move_only_loan(
        &self,
        expression: ExpressionId,
        parameter: UnitTypeId,
    ) -> Result<Option<Slot>, LoweringError> {
        let mut root = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        let (payload, span) = self.node(root)?;
        let id = self.unit(root);
        if self.inputs.typed.non_null_use(id).is_some()
            || self
                .inputs
                .constant_owned
                .is_some_and(|owned| owned.materialization_at(id).is_some())
        {
            return Ok(None);
        }
        match payload {
            Expression::Name => {
                let Some(&symbol) = self.inputs.references.get(&(span.start(), span.end())) else {
                    return Ok(None);
                };
                let is_map_for_component = self.loops.iter().any(|frame| {
                    frame.map_for.is_some_and(|map_for| {
                        map_for.key_binding == symbol || map_for.value_binding == symbol
                    })
                });
                if !self.move_only(parameter) && !is_map_for_component {
                    return Ok(None);
                }
                Ok((self.symbol_type(symbol) == Some(parameter))
                    .then(|| self.borrowed.get(&symbol).copied())
                    .flatten()
                    // An exclusive parameter uses the ordinary shared reborrow path.
                    .filter(|slot| {
                        matches!(
                            self.body.slots[slot.0],
                            EntityType::Loan {
                                kind: LoanKind::Shared,
                                ..
                            }
                        )
                    }))
            }
            Expression::This => {
                if !self.move_only(parameter) {
                    return Ok(None);
                }
                Ok(self
                    .inputs
                    .receiver
                    .filter(|receiver| {
                        receiver.mode == lang_frontend::type_checking::ParameterMode::Borrow
                            && receiver.ty == parameter
                    })
                    .and(self.receiver)
                    .or_else(|| {
                        let symbol = self
                            .inputs
                            .references
                            .get(&(span.start(), span.end()))
                            .copied()?;
                        (self.symbol_type(symbol) == Some(parameter))
                            .then(|| self.borrowed.get(&symbol).copied())
                            .flatten()
                    }))
            }
            _ => Ok(None),
        }
    }

    /// `owner.field` of a MoveOnly type lent to a Borrow call parameter via `SharedHeapFieldLoan`.
    pub(in crate::ssa::refine::build) fn borrowed_string_field_loan(
        &mut self,
        expression: ExpressionId,
        parameter: UnitTypeId,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        if let crate::ssa::refine::RefineBody::Lambda(thunk) = &self.inputs.body
            && let Some(proof) = thunk
                .mbc02_field
                .as_deref()
                .filter(|proof| proof.operand == self.unit(expression))
        {
            let proof = proof.clone();
            if proof.target != parameter {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            let parent = self
                .borrowed
                .get(&proof.formal)
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let owner = self.ssa_type(proof.owner, span)?;
            let target = self.ssa_type(proof.target, span)?;
            if self.body.slots[parent.0]
                != (EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: owner,
                })
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            let field = self
                .types
                .field_indices
                .get(&(proof.owner, proof.field))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let child = self.value(
                ROp::SharedFieldLoan {
                    base: parent,
                    field,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                proof.begin,
            )?;
            return Ok(Some((
                child,
                vec![child],
                vec![proof.receiver.expression()],
            )));
        }
        let is_deinit = self.inputs.function_item.is_some_and(|item| {
            matches!(
                self.inputs
                    .parsed
                    .ast()
                    .items()
                    .get(item)
                    .map(|node| node.payload()),
                Ok(lang_frontend::parser::Item::Deinit { .. })
            )
        });
        if !self.move_only(parameter) && !is_deinit {
            return Ok(None);
        }
        let mut root = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        let id = self.unit(root);
        let Some(projection) = self.inputs.typed.aggregate_projection(id) else {
            return Ok(None);
        };
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.c(projection.ty()) != parameter
        {
            return Ok(None);
        }
        if self.inputs.borrowed_case_field(id).is_some() {
            return self.field_projection_loan(root, span).map(Some);
        }
        if let Some(loan) =
            self.named_tagged_payload_loan(projection, parameter, self.span(expression), span)?
        {
            return Ok(Some(loan));
        }
        Ok(Some(
            self.field_projection_loan(root, self.span(expression))?,
        ))
    }

    /// Borrows the active field of a checked, named tagged owner without moving it.
    fn named_tagged_payload_loan(
        &mut self,
        projection: lang_frontend::type_checking::UnitAggregateProjectionDescriptor,
        parameter: UnitTypeId,
        arg_span: Span,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        let lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) =
            projection.receiver()
        else {
            return Ok(None);
        };
        let Some(lang_frontend::type_checking::UnitTypeKind::EnumCase { case, root }) = self
            .inputs
            .typed
            .expression_type(receiver)
            .and_then(|ty| self.inputs.typed.types().get(ty))
            .cloned()
        else {
            return Ok(None);
        };
        if receiver.source_unit() != self.inputs.source_unit {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let root_ty = self.c(root);
        let receiver_expr = receiver.expression();
        let receiver_root = self.ungrouped_expr(receiver_expr)?;
        let (Expression::Name, receiver_span) = self.node(receiver_root)? else {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        };
        let symbol = self.reference(receiver_span)?;
        let owner = *self
            .bindings
            .get(&symbol)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, receiver_span))?;
        let (_, variant, payload_agg) = self.variant(root_ty, case, span)?;
        let field = self
            .types
            .field_indices
            .get(&(root_ty, projection.field()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let target = self.payload_ssa_type(parameter, span)?;
        let base = self.value(
            ROp::TaggedPayloadPlace { owner, variant },
            EntityType::Place(payload_agg),
            arg_span,
        )?;
        let place = self.value(
            ROp::FieldPlace { base, field },
            EntityType::Place(target),
            arg_span,
        )?;
        let field_loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            arg_span,
        )?;
        Ok(Some((field_loan, vec![field_loan], vec![receiver_expr])))
    }

    /// Resolves a single- or multi-hop class field projection `r.f1.f2...` into a leaf
    /// `SharedHeapFieldLoan`, all created loans in creation order, and the receiver
    /// expressions encountered from root to immediate parent.
    pub(in crate::ssa::refine::build) fn field_projection_loan(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<ProjectionLoan, LoweringError> {
        let mut root = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        let id = self.unit(root);
        let indexed_field = self.inputs.indexed_lexical_field(id);
        #[cfg(all(test, feature = "loan-observation-test-support"))]
        let indexed_field =
            indexed_field || crate::ssa::refine::brx04_private::field_origin(self.inputs, id);
        let span = if indexed_field { self.span(root) } else { span };

        let projection = self
            .inputs
            .typed
            .aggregate_projection(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if let Some(field) = self.inputs.lent_case_field(id) {
            let (base, proof) = self.borrowed_case_loan(field, span)?;
            let target = self.payload_ssa_type(self.c(projection.ty()), span)?;
            let loan = self.value(
                ROp::SharedFieldLoan {
                    base,
                    field: field.index,
                },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                span,
            )?;
            let reads = match projection.receiver() {
                lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(
                    receiver,
                ) => vec![receiver.expression()],
                lang_frontend::type_checking::UnitAggregateProjectionReceiver::This(_) => {
                    Vec::new()
                }
            };
            return Ok((loan, proof.into_iter().chain([loan]).collect(), reads));
        }
        let field_type = self.c(projection.ty());
        if self.inputs.lends_case_payload(root)
            || self
                .inputs
                .owned_local_result_nullable_string_payload(id, field_type)
                == Some(projection)
        {
            return self
                .named_tagged_payload_loan(projection, field_type, self.span(root), span)?
                .ok_or_else(|| error(LoweringErrorKind::InvalidModel, span));
        }
        if let Some(source) = self.held_container(root)? {
            let target = self.ssa_type(field_type, span)?;
            let loan = self.value(
                ROp::SharedReborrow { source },
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                span,
            )?;
            return Ok((loan, vec![loan], Vec::new()));
        }
        if let Some(result) = self.shared_current_heap_field(projection, span)? {
            return Ok(result);
        }
        let (base_loan, mut created, drops, owner_type) = match projection.receiver() {
            lang_frontend::type_checking::UnitAggregateProjectionReceiver::Expression(receiver)
                if receiver.source_unit() == self.inputs.source_unit =>
            {
                let mut ungrouped = receiver.expression();
                while let (Expression::Group { expression: inner }, _) = self.node(ungrouped)? {
                    ungrouped = inner;
                }
                if self
                    .inputs
                    .typed
                    .aggregate_projection(self.unit(ungrouped))
                    .is_some()
                {
                    let (parent_loan, created, mut drops) =
                        self.field_projection_loan(receiver.expression(), span)?;
                    let owner_type = self.expression_type(ungrouped)?;
                    drops.push(receiver.expression());
                    (parent_loan, created, drops, owner_type)
                } else if self.inputs.value_element(self.unit(ungrouped)).is_some() {
                    let element = self.expression_type(ungrouped)?;
                    let (loan, created, reads) = self
                        .borrowed_container_element_loan(receiver.expression(), element, span)?
                        .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                    (loan, created, reads, element)
                } else if let Some(access) = self.box_value_access(ungrouped)
                    && !matches!(
                        access.owner,
                        crate::ssa::refine::box_value::BoxValueOwner::Temporary
                    )
                {
                    let owner_type = access.payload;
                    let (parent, created, owners) = self.box_value_call_loan(access, span)?;
                    // The final use can belong to the name inside a group. Replay the
                    // skipped expressions from the handle up to the grouped payload.
                    let mut reads = Vec::new();
                    for mut read in
                        std::iter::once(receiver.expression()).chain(owners.into_iter().rev())
                    {
                        reads.push(read);
                        while let (Expression::Group { expression }, _) = self.node(read)? {
                            read = expression;
                            reads.push(read);
                        }
                    }
                    reads.reverse();
                    (parent, created, reads, owner_type)
                } else if self
                    .inputs
                    .typed
                    .rc_operation(self.unit(ungrouped))
                    .is_some_and(|rc| {
                        rc.kind() == lang_frontend::type_checking::RcOperationKind::Value
                    })
                {
                    let (parent, created, mut drops) = self.rc_payload_loan(ungrouped, span)?;
                    let owner_type = self.expression_type(ungrouped)?;
                    drops.push(receiver.expression());
                    (parent, created, drops, owner_type)
                } else if let (Expression::Name, receiver_span) = self.node(ungrouped)?
                    && let Ok(symbol) = self.reference(receiver_span)
                    && !self.borrowed.contains_key(&symbol)
                    && self.narrowed_view(ungrouped)?.is_none()
                {
                    let owner_type = match self.inputs.typed.non_null_use(self.unit(ungrouped)) {
                        Some(fact) => self.c(fact.narrowed_type()),
                        None => self.expression_type(ungrouped)?,
                    };
                    if self.is_class(owner_type) {
                        let owner = *self
                            .bindings
                            .get(&symbol)
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, receiver_span))?;
                        let owner_ssa = self.ssa_type(owner_type, span)?;
                        let payload_ssa = *self
                            .types
                            .heap_payloads
                            .get(&owner_ssa)
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                        let base = self.value(
                            ROp::HeapPayloadPlace { owner },
                            EntityType::Place(payload_ssa),
                            receiver_span,
                        )?;
                        let field = self
                            .types
                            .field_indices
                            .get(&(owner_type, projection.field()))
                            .copied()
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                        let target = self.ssa_type(self.c(projection.ty()), span)?;
                        let place = self.value(
                            ROp::FieldPlace { base, field },
                            EntityType::Place(target),
                            span,
                        )?;
                        let field_loan = self.value(
                            ROp::BorrowBegin {
                                place,
                                kind: LoanKind::Shared,
                            },
                            EntityType::Loan {
                                kind: LoanKind::Shared,
                                target,
                            },
                            span,
                        )?;
                        return Ok((field_loan, vec![field_loan], vec![ungrouped]));
                    }
                    let (owner, owner_type, receiver_expr) =
                        self.projection_owner(projection.receiver(), span)?;
                    let owner_loan = self.owner_loan(owner, LoanKind::Shared, span)?;
                    let owner_loan = self.shared_operand(owner_loan, span)?;
                    let mut created = Vec::new();
                    if owner_loan.scoped {
                        created.push(owner_loan.loan);
                    }
                    let drops = receiver_expr.into_iter().collect();
                    (owner_loan.loan, created, drops, owner_type)
                } else {
                    let (owner, owner_type, receiver_expr) =
                        self.projection_owner(projection.receiver(), span)?;
                    let owner_loan = self.owner_loan(owner, LoanKind::Shared, span)?;
                    let owner_loan = self.shared_operand(owner_loan, span)?;
                    let mut created = Vec::new();
                    if owner_loan.scoped {
                        created.push(owner_loan.loan);
                    }
                    let drops = receiver_expr.into_iter().collect();
                    (owner_loan.loan, created, drops, owner_type)
                }
            }
            _ => {
                let (owner, owner_type, receiver_expr) =
                    self.projection_owner(projection.receiver(), span)?;
                let owner_loan = self.owner_loan(owner, LoanKind::Shared, span)?;
                let owner_loan = self.shared_operand(owner_loan, span)?;
                let mut created = Vec::new();
                if owner_loan.scoped {
                    created.push(owner_loan.loan);
                }
                let drops = receiver_expr.into_iter().collect();
                (owner_loan.loan, created, drops, owner_type)
            }
        };
        let field = self
            .types
            .field_indices
            .get(&(owner_type, projection.field()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let target = self.ssa_type(self.c(projection.ty()), span)?;
        let op = if self.is_value_class(owner_type) {
            ROp::SharedFieldLoan {
                base: base_loan,
                field,
            }
        } else {
            ROp::SharedHeapFieldLoan {
                base: base_loan,
                field,
            }
        };
        let field_loan = self.value(
            op,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            },
            span,
        )?;
        created.push(field_loan);
        Ok((field_loan, created, drops))
    }

    /// A Borrow member receiver spelled as a checked field projection
    /// (`owner.field.method()`, `r.error.method()`). The receiver must lend
    /// the field in place; evaluating it as a value would copy a MoveOnly
    /// field out of its owner (SPEC-0961).
    pub(in crate::ssa::refine::build) fn is_class_field_receiver(
        &self,
        expression: ExpressionId,
        receiver: UnitTypeId,
    ) -> Result<bool, LoweringError> {
        let mut root = expression;
        while let (Expression::Group { expression: inner }, _) = self.node(root)? {
            root = inner;
        }
        Ok(self
            .inputs
            .typed
            .aggregate_projection(self.unit(root))
            .is_some_and(|projection| {
                projection.kind() == UnitAggregateProjectionKind::Field
                    && self.c(projection.ty()) == self.c(receiver)
            }))
    }

    pub(in crate::ssa::refine::build) fn is_class(&self, ty: UnitTypeId) -> bool {
        let Some(UnitTypeKind::Nominal { declaration, .. }) = self.inputs.typed.types().get(ty)
        else {
            return false;
        };
        self.inputs
            .typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| nominal.kind() == NominalKind::Class)
    }
}
