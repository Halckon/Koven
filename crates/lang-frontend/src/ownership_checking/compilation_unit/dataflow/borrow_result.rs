use super::{AccessKind, Checker, ExpressionUse, Flows, OwnershipCheckingError, State};
use crate::ownership_checking::{
    UnitLoanTarget as LoanTarget,
    borrow_result::{
        BorrowReturnOriginFact, IndexedBorrowReturnTrace, ReturnSource, borrow_return_source,
        origin_expression,
    },
};
use crate::{
    ast::{ExpressionId, ItemId},
    diagnostic::{Diagnostic, Severity, codes},
    name_resolution::{CompilationUnitNames, DeclarationId, SymbolKind, UnitSymbolId},
    parser::{
        BorrowReturnSource, FunctionForm, FunctionResultSource, Item, NameMarker, ParsedFile,
        ValueParameter,
    },
    source::{SourceMap, Span},
    type_checking::{
        BorrowReturnContract, BorrowReturnOrigin, BuiltinType, CallableResultSource,
        CompilationUnitTypes, ParameterMode, UnitAggregateProjectionDescriptor,
        UnitAggregateProjectionKind, UnitCallableTarget, UnitElementPlaceDescriptor, UnitItemId,
        UnitTypeId, UnitTypeKind, UnitTypeRefId,
    },
};

// Preserve the index and fields in evaluation order. The terminal element
// region is only a conflict check; it is not the returned leaf.
struct IndexedReturnPath {
    address: UnitElementPlaceDescriptor,
    middle: Option<UnitAggregateProjectionDescriptor>,
    leaf: UnitAggregateProjectionDescriptor,
}

impl IndexedReturnPath {
    fn consists_of_fields(&self) -> bool {
        self.leaf.kind() == UnitAggregateProjectionKind::Field
            && self
                .middle
                .is_none_or(|field| field.kind() == UnitAggregateProjectionKind::Field)
    }
}

// This observation is branch-local: it is created only after the normal edge
// has passed the access check. It is not a publication or lowering receipt.
struct CheckedIndexedReturn<'a> {
    path: IndexedReturnPath,
    source: ReturnSource<UnitSymbolId>,
    return_span: Span,
    authority: Option<IndexedReturnAuthority<'a>>,
}

/// Ownership access was checked, but publication must still prove the ordered
/// producer and actual ordinary caller retirement. Keeping the obstruction as
/// a typed value permits future deferred evaluation without erasing errors.
pub(super) struct IndexedBorrowPublicationObligation {
    producer: IndexedBorrowReturnTrace,
    source_span: Span,
}

impl IndexedBorrowPublicationObligation {
    pub(super) fn producer_trace(&self) -> IndexedBorrowReturnTrace {
        self.producer
    }

    pub(super) fn refusal(
        &self,
        sources: &SourceMap,
    ) -> Result<Diagnostic, OwnershipCheckingError> {
        indexed_publication_refusal(sources, self.producer.return_span, self.source_span)
    }
}

fn indexed_publication_refusal(
    sources: &SourceMap,
    return_span: Span,
    source_span: Span,
) -> Result<Diagnostic, OwnershipCheckingError> {
    let mut diagnostic = Diagnostic::new(
        sources,
        Severity::Error,
        codes::catalog()?.resolve(codes::UNSUPPORTED_BORROW_FLOW)?,
        crate::ownership_checking::borrow_result::INDEXED_RETURN_REFUSAL,
        return_span,
    )?;
    diagnostic.add_label(sources, source_span, "required borrow source declared here")?;
    Ok(diagnostic)
}

/// Both values follow the same stack when a nested callable replaces or
/// suspends the outer borrow contract.
#[derive(Clone, Copy)]
pub(super) struct BorrowReturnContext {
    item: UnitItemId,
    source: ReturnSource<UnitSymbolId>,
}

impl BorrowReturnContext {
    pub(super) const fn source(self) -> ReturnSource<UnitSymbolId> {
        self.source
    }
}

/// The exact typed body and canonical top-level producer, not a signature-only
/// or source-text identity. This is not the Final gate or caller authorization.
struct IndexedReturnAuthority<'a> {
    typed: &'a CompilationUnitTypes,
    item: UnitItemId,
    declaration: DeclarationId,
    declared_contract: BorrowReturnContract,
}

enum IndexedReturnCheck<'a> {
    NotApplicable,
    AccessRefused,
    Observed(Box<CheckedIndexedReturn<'a>>),
}

impl<'a> Checker<'a> {
    pub(super) fn borrow_return_source(
        &self,
        item: ItemId,
        form: FunctionForm,
        parameters: &[ValueParameter],
        receiver: Option<UnitSymbolId>,
    ) -> Option<BorrowReturnContext> {
        let source = borrow_return_source(self.sources, form, parameters, receiver, |marker| {
            self.marker_symbol(marker).copied()
        })?;
        Some(BorrowReturnContext {
            item: UnitItemId::new(self.source_unit, item),
            source,
        })
    }

    pub(super) fn borrowed_call_source(&self, expression: ExpressionId) -> Option<ExpressionId> {
        let (operand, parameter) = self.borrowed_call_source_operand(expression)?;
        parameter
            .is_none_or(|expected| !self.borrow_needs_nullable_conversion(operand, expected))
            .then_some(operand)
    }

    // Keep recognition of a borrow call separate from admission of its source as a place.
    pub(super) fn borrowed_call_source_operand(
        &self,
        expression: ExpressionId,
    ) -> Option<(ExpressionId, Option<UnitTypeId>)> {
        if let Some(descriptor) = self
            .typed
            .map_require_value(self.unit_expression(expression))
        {
            return Some((descriptor.receiver().expression(), None));
        }

        let call = self.typed.call(self.unit_expression(expression))?;
        if let Some(range) = self.typed.diagnostic_range_construction(call.expression()) {
            return Some((range.source().expression(), None));
        }
        let crate::parser::Expression::Call { arguments, .. } = self
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .ok()?
            .payload()
        else {
            return None;
        };
        let origin = match call.result_source() {
            CallableResultSource::Borrow(contract) => contract.origin(),
            CallableResultSource::Carrier(contract) if self.range_call_is_proven(call) => {
                contract.origin()
            }
            _ => return None,
        };
        match origin {
            BorrowReturnOrigin::Parameter(index) => {
                let mapping = call
                    .arguments()
                    .iter()
                    .find(|arg| arg.parameter_index() == index)?;
                let operand = arguments.get(mapping.argument_index())?.value;
                let parameter = matches!(call.result_source(), CallableResultSource::Borrow(_))
                    .then(|| mapping.parameter_type());
                Some((operand, parameter))
            }
            BorrowReturnOrigin::Receiver
                if matches!(
                    call.result_source(),
                    CallableResultSource::Borrow(_) | CallableResultSource::Carrier(_)
                ) =>
            {
                match call.receiver()?.origin() {
                    crate::type_checking::UnitCallReceiverOrigin::Expression(id)
                        if id.source_unit() == self.source_unit =>
                    {
                        Some((id.expression(), None))
                    }
                    _ => None,
                }
            }
            BorrowReturnOrigin::Receiver => None,
        }
    }

    pub(super) fn borrowed_call_implicit_this(
        &self,
        expression: ExpressionId,
    ) -> Option<DeclarationId> {
        let call = self.typed.call(self.unit_expression(expression))?;
        let CallableResultSource::Borrow(contract) = call.result_source() else {
            return None;
        };
        if contract.origin() != BorrowReturnOrigin::Receiver {
            return None;
        }
        match call.receiver()?.origin() {
            crate::type_checking::UnitCallReceiverOrigin::ImplicitThis(owner) => Some(owner),
            _ => None,
        }
    }

    fn receiver_borrow_return_target(
        &self,
        mut expression: ExpressionId,
        receiver_owner: DeclarationId,
    ) -> Result<Option<LoanTarget>, OwnershipCheckingError> {
        loop {
            match self.parsed.ast().expressions().get(expression)?.payload() {
                crate::parser::Expression::Group { expression: inner } => expression = *inner,
                crate::parser::Expression::Call { .. } => {
                    if let Some(source) = self.borrowed_call_source(expression) {
                        expression = source;
                    } else if let Some(owner) = self.borrowed_call_implicit_this(expression) {
                        return Ok((owner == receiver_owner).then_some(LoanTarget::This(owner)));
                    } else {
                        return Ok(None);
                    }
                }
                crate::parser::Expression::Name
                | crate::parser::Expression::This
                | crate::parser::Expression::Member { .. } => {
                    if self.expression_is_this(expression)? {
                        return Ok(Some(LoanTarget::This(receiver_owner)));
                    }
                    return Ok(self.place(expression)?.and_then(|place| {
                        let is_receiver_field = self
                            .typed
                            .signatures()
                            .declaration(receiver_owner)
                            .and_then(|d| d.nominal())
                            .is_some_and(|nominal| {
                                nominal
                                    .fields()
                                    .iter()
                                    .any(|field| field.symbol() == place.root())
                            });
                        is_receiver_field.then_some(LoanTarget::Place(place))
                    }));
                }
                _ => return Ok(None),
            }
        }
    }

    // A narrowed read can still refer to storage already laid out as the requested nullable.
    pub(super) fn borrow_needs_nullable_conversion(
        &self,
        expression: ExpressionId,
        expected: UnitTypeId,
    ) -> bool {
        let Some(actual) = self.typed.expression_type(self.unit_expression(expression)) else {
            return false;
        };
        actual != expected
            && matches!(
                self.typed.types().get(expected),
                Some(UnitTypeKind::Nullable(_))
            )
            && !matches!(
                self.typed.types().get(actual),
                None | Some(UnitTypeKind::Error | UnitTypeKind::Deferred(_))
            )
            && self
                .expression_root_symbol(expression)
                .ok()
                .flatten()
                .and_then(|symbol| self.typed.symbol_type(symbol))
                != Some(expected)
    }

    pub(super) fn check_borrow_call_use(
        &mut self,
        expression: ExpressionId,
        owned: bool,
    ) -> Result<(), OwnershipCheckingError> {
        if self.check_range_call_use(expression, owned)? {
            return Ok(());
        }
        let Some(contract) = self
            .typed
            .call_borrow_return(self.unit_expression(expression))
        else {
            return Ok(());
        };
        if !owned && self.allowed_borrow_call == Some(expression) {
            return Ok(());
        }
        let (code, message) = if owned {
            (
                codes::BORROW_RESULT_ESCAPE,
                "borrow result cannot be delivered to an owned destination",
            )
        } else {
            (
                codes::UNSUPPORTED_BORROW_FLOW,
                "caller borrow result continuation is not yet proven",
            )
        };
        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            codes::catalog()?.resolve(code)?,
            message,
            self.parsed.ast().expressions().get(expression)?.span(),
        )?;
        diagnostic.add_label(
            self.sources,
            contract.marker_span(),
            "borrow result declared here",
        )?;
        self.diagnostics.push(diagnostic);
        Ok(())
    }

    pub(super) fn check_borrow_return(
        &mut self,
        expression: ExpressionId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let Some(source) = self.current_borrow_return.map(BorrowReturnContext::source) else {
            return self.check_escaping_expression(
                expression,
                state,
                ExpressionUse::Consume {
                    parameter_span: None,
                },
            );
        };
        if matches!(
            self.parsed.ast().expressions().get(expression)?.payload(),
            crate::parser::Expression::If { .. } | crate::parser::Expression::When { .. }
        ) {
            self.diagnostics.push(Diagnostic::new(
                self.sources,
                Severity::Error,
                codes::catalog()?.resolve(codes::UNSUPPORTED_BORROW_FLOW)?,
                "borrow return control-flow origin is not yet proven",
                self.parsed.ast().expressions().get(expression)?.span(),
            )?);
            return Ok(Flows::next(state));
        }
        if source.new_range
            && !self
                .borrow_result_call(expression)
                .is_some_and(|id| self.range_expression_is_proven(id))
        {
            self.diagnostics.push(Diagnostic::new(
                self.sources,
                Severity::Error,
                codes::catalog()?.resolve(codes::UNSUPPORTED_BORROW_FLOW)?,
                "new range return requires an actual construction or proven producer forwarding",
                self.parsed.ast().expressions().get(expression)?.span(),
            )?);
            return Ok(Flows::next(state));
        }
        let return_prefix = source
            .new_range
            .then(|| {
                let carrier = self.borrow_result_call(expression)?;
                let (producer, operand) = self.range_producers.inline_identity(
                    self.unit_expression(carrier),
                    source.marker,
                    source.span,
                )?;
                let place = self.place(operand).ok()??;
                (place.is_root()
                    && Some(place.root()) == source.symbol
                    && self.symbol_kind(place.root())
                        == Some(crate::name_resolution::SymbolKind::ValueParameter)
                    && self.bindings.get(&place.root()).is_some_and(|binding| {
                        binding.kind() == super::OwnershipBindingKind::Shared
                    })
                    && !state.moved.contains_key(&place.root())
                    && !state.borrow_bindings.contains_key(&place.root()))
                .then_some((carrier, producer, place))
            })
            .flatten();
        let previous_inline = return_prefix.as_ref().map(|(carrier, producer, _)| {
            self.inline_range
                .replace(super::inline_range_custody::Scope {
                    carrier: *carrier,
                    producer: *producer,
                    destination: super::inline_range_custody::Destination::Return,
                    loan: None,
                })
        });
        let loan_start = self.loans.len();
        let before = self.diagnostics.len();
        let previous = std::mem::replace(&mut self.checking_borrow_return, true);
        let call = self.borrow_result_call(expression);
        let allowed = std::mem::replace(&mut self.allowed_borrow_call, call);
        let nested = self.enter_nested_borrow_return(expression, &state);
        let receiver_element = if source.is_receiver && !source.new_range && source.symbol.is_some()
        {
            let mut inner = expression;
            while let crate::parser::Expression::Group { expression: next } =
                self.parsed.ast().expressions().get(inner)?.payload()
            {
                inner = *next;
            }
            let id = self.unit_expression(inner);
            self.typed
                .element_place(id)
                .map(|d| d.receiver())
                .or_else(|| self.typed.range_element_place(id).map(|d| d.receiver()))
                .filter(|r| r.source_unit() == self.source_unit)
                .map(|r| r.expression())
        } else {
            None
        };
        let usage = if receiver_element.is_some() {
            ExpressionUse::Place {
                parameter_span: None,
            }
        } else {
            ExpressionUse::Read
        };
        let checked = self.check_expression(expression, state, usage);
        self.restore_nested_borrow_return(nested);
        self.checking_borrow_return = previous;
        self.allowed_borrow_call = allowed;
        let inline = previous_inline
            .and_then(|previous| std::mem::replace(&mut self.inline_range, previous));
        let mut flows = checked?;
        let Some(next) = flows.next.as_mut() else {
            return Ok(flows);
        };
        let Some(symbol) = source.symbol else {
            if source.is_receiver
                && !source.new_range
                && let Some(receiver) = self.current_receiver
                && receiver.mode == ParameterMode::Borrow
            {
                let needs_conversion = self
                    .typed
                    .type_ref_type(UnitTypeRefId::new(self.source_unit, source.type_ref))
                    .is_some_and(|expected| {
                        self.borrow_needs_nullable_conversion(expression, expected)
                    });
                let target = if !needs_conversion {
                    self.receiver_borrow_return_target(expression, receiver.owner)?
                } else {
                    None
                };
                if let Some(target) = target {
                    if self.diagnostics.len() == before {
                        if let Some(call) = self.borrow_result_call(expression) {
                            let argument = self
                                .borrowed_call_source(call)
                                .or_else(|| self.borrowed_call_implicit_this(call).map(|_| call));
                            if let Some(argument) = argument {
                                self.borrow_results.forwarded.push(
                                    crate::ownership_checking::BorrowSourceLoan {
                                        call: self.unit_expression(call),
                                        argument: self.unit_expression(argument),
                                    },
                                );
                            }
                        }
                        self.borrow_return_origins.push(BorrowReturnOriginFact::new(
                            self.unit_expression(expression),
                            target,
                            source.marker,
                        ));
                    }
                } else {
                    let mut diagnostic = Diagnostic::new(
                        self.sources,
                        Severity::Error,
                        codes::catalog()?.resolve(codes::INVALID_BORROW_CONTRACT)?,
                        if needs_conversion {
                            "returned borrow requires existing nullable storage"
                        } else {
                            "returned borrow does not originate from the declared source"
                        },
                        self.parsed.ast().expressions().get(expression)?.span(),
                    )?;
                    diagnostic.add_label(
                        self.sources,
                        source.span,
                        "required borrow source declared here",
                    )?;
                    self.diagnostics.push(diagnostic);
                }
                return Ok(flows);
            }
            self.diagnostics.push(Diagnostic::new(
                self.sources,
                Severity::Error,
                codes::catalog()?.resolve(codes::UNSUPPORTED_BORROW_FLOW)?,
                "borrow result source requires an unsupported receiver or inout continuation",
                source.marker,
            )?);
            return Ok(flows);
        };
        let origin = origin_expression(self.parsed, expression, |call| {
            self.borrowed_call_source(call)
        })?;
        let mut place = origin
            .map(|origin| self.place(origin))
            .transpose()?
            .flatten();
        if place.is_none()
            && let Some(recv) = receiver_element
            && let Some(recv_place) = self.place(recv)?
            && recv_place.is_root()
            && recv_place.root() == symbol
        {
            place = Some(recv_place);
        }
        let needs_conversion = self
            .typed
            .type_ref_type(UnitTypeRefId::new(self.source_unit, source.type_ref))
            .is_some_and(|expected| self.borrow_needs_nullable_conversion(expression, expected));
        if place.is_none()
            && self.diagnostics.len() == before
            && self.reject_unlowered_indexed_return(expression, source, symbol, next)?
        {
            return Ok(flows);
        }
        if let Some(place) = place.filter(|place| place.root() == symbol && !needs_conversion) {
            if self.diagnostics.len() == before {
                let inline_source = {
                    if let Some((carrier, producer, root)) = return_prefix {
                        let Some(pair) = self.exact_range_return_acquisitions(
                            carrier,
                            producer,
                            root,
                            inline.and_then(|s| s.loan),
                            loan_start,
                            &flows,
                        ) else {
                            self.emit_borrow_binding_diagnostic(
                                codes::UNSUPPORTED_BORROW_FLOW,
                                "range return lacks its live entry-source pair",
                                self.parsed.ast().expressions().get(expression)?.span(),
                            )?;
                            return Ok(flows);
                        };
                        Some(pair)
                    } else {
                        None
                    }
                };
                if let Some(call) = self.borrow_result_call(expression)
                    && let Some(argument) = self.borrowed_call_source(call)
                {
                    self.borrow_results.forwarded.push(
                        crate::ownership_checking::BorrowSourceLoan {
                            call: self.unit_expression(call),
                            argument: self.unit_expression(argument),
                        },
                    );
                }
                if source.new_range {
                    self.borrow_results.range_returns.push(
                        crate::ownership_checking::RangeReturnOriginFact::new(
                            self.unit_expression(expression),
                            LoanTarget::Place(place),
                            source.marker,
                        )
                        .with_inline_source(inline_source),
                    );
                } else {
                    self.borrow_return_origins.push(BorrowReturnOriginFact::new(
                        self.unit_expression(expression),
                        LoanTarget::Place(place),
                        source.marker,
                    ));
                }
            }
        } else {
            let mut diagnostic = Diagnostic::new(
                self.sources,
                Severity::Error,
                codes::catalog()?.resolve(codes::INVALID_BORROW_CONTRACT)?,
                if needs_conversion {
                    "returned borrow requires existing nullable storage"
                } else {
                    "returned borrow does not originate from the declared source"
                },
                self.parsed.ast().expressions().get(expression)?.span(),
            )?;
            diagnostic.add_label(
                self.sources,
                source.span,
                "required borrow source declared here",
            )?;
            self.diagnostics.push(diagnostic);
        }
        Ok(flows)
    }

    /// A staged obligation grants only ordinary traversal of its checked
    /// address, never a copy-read fact or a public return contract.
    pub(super) fn staged_indexed_return_address(
        &self,
        expression: crate::type_checking::UnitExpressionId,
    ) -> Option<ExpressionId> {
        let [pending] = self.indexed_publication_obligations.as_deref()? else {
            return None;
        };
        (pending.producer.leaf.expression() == expression)
            .then(|| pending.producer.address.expression().expression())
    }

    fn reject_unlowered_indexed_return(
        &mut self,
        expression: ExpressionId,
        source: ReturnSource<UnitSymbolId>,
        root: UnitSymbolId,
        state: &mut State,
    ) -> Result<bool, OwnershipCheckingError> {
        let observed = match self.observe_indexed_return(expression, source, root, state)? {
            IndexedReturnCheck::NotApplicable => return Ok(false),
            IndexedReturnCheck::AccessRefused => return Ok(true),
            IndexedReturnCheck::Observed(observed) => observed,
        };
        // Never publish a place with the last fields erased. Acceptance
        // requires an exact ordered return/caller consumer first.
        debug_assert_eq!(
            observed.path.leaf.expression(),
            self.unit_expression(expression),
        );
        if let Some(authority) = observed.authority {
            debug_assert!(authority.typed.is_same_analysis(self.typed));
            debug_assert_eq!(
                Some(authority.item),
                self.current_borrow_return.map(|context| context.item),
            );
            let obligation = IndexedBorrowPublicationObligation {
                producer: IndexedBorrowReturnTrace {
                    return_span: observed.return_span,
                    declaration: authority.declaration,
                    item: authority.item,
                    source: root,
                    declared_contract: authority.declared_contract,
                    address: observed.path.address,
                    middle: observed.path.middle,
                    leaf: observed.path.leaf,
                },
                source_span: observed.source.span,
            };
            self.borrow_results
                .indexed_return_traces
                .push(obligation.producer);
            if let Some(pending) = &mut self.indexed_publication_obligations {
                pending.push(obligation);
                return Ok(true);
            }
            // Until the ordinary route has an exact consumer, every obligation
            // still reports the existing diagnostic at its original location.
            self.diagnostics.push(obligation.refusal(self.sources)?);
        } else {
            self.diagnostics.push(indexed_publication_refusal(
                self.sources,
                observed.return_span,
                observed.source.span,
            )?);
        }
        Ok(true)
    }

    // The receiver and index were evaluated by the expression walk. Observe
    // the ordered path only on that existing normal edge; do not replay it.
    fn observe_indexed_return(
        &mut self,
        expression: ExpressionId,
        source: ReturnSource<UnitSymbolId>,
        root: UnitSymbolId,
        state: &mut State,
    ) -> Result<IndexedReturnCheck<'a>, OwnershipCheckingError> {
        use IndexedReturnCheck::{AccessRefused, NotApplicable, Observed};

        if source.new_range
            || source.symbol != Some(root)
            || source.marker.source_id() != self.parsed.source_id()
            || root.source_unit() != self.source_unit
            || self.symbol_kind(root) != Some(SymbolKind::ValueParameter)
            || !self
                .bindings
                .get(&root)
                .is_some_and(|binding| binding.kind() == super::OwnershipBindingKind::Shared)
            || state.borrow_bindings.contains_key(&root)
        {
            return Ok(NotApplicable);
        }
        let Some(string) = self.typed.types().builtin(BuiltinType::String) else {
            return Ok(NotApplicable);
        };
        if self
            .typed
            .type_ref_type(UnitTypeRefId::new(self.source_unit, source.type_ref))
            != Some(string)
        {
            return Ok(NotApplicable);
        }
        let Some((address, middle, leaf)) = self
            .typed
            .bounded_indexed_field_path(self.unit_expression(expression), string)
        else {
            return Ok(NotApplicable);
        };
        let path = IndexedReturnPath {
            address,
            middle,
            leaf,
        };
        let indexed = path.address.expression().expression();
        if !path.consists_of_fields()
            || path.leaf.expression() != self.unit_expression(expression)
            || self.qualified_element_address(indexed)? != Some(path.address)
        {
            return Ok(NotApplicable);
        }
        let Some(element) = self.place(indexed)? else {
            return Ok(NotApplicable);
        };
        if element.root() != root || !matches!(element.as_terminal_element_path(), Some(([], [_])))
        {
            return Ok(NotApplicable);
        }
        let span = self.parsed.ast().expressions().get(expression)?.span();
        if !self.access_place(&element, AccessKind::SharedLoan, span, None, state)? {
            return Ok(AccessRefused);
        }
        Ok(Observed(Box::new(CheckedIndexedReturn {
            path,
            source,
            return_span: span,
            authority: self.current_borrow_return.and_then(|context| {
                indexed_return_authority(self.names, self.parsed, self.typed, context, root)
            }),
        })))
    }

    fn exact_range_return_acquisitions(
        &self,
        carrier: ExpressionId,
        producer: ExpressionId,
        root: super::UnitOwnershipPlace,
        upstream: Option<super::inline_range_custody::Upstream>,
        loan_start: usize,
        flows: &Flows,
    ) -> Option<
        [crate::ownership_checking::BorrowSourceLoan<crate::type_checking::UnitExpressionId>; 2],
    > {
        use super::{ActiveLoanOwner, ActiveLoanTarget};
        use crate::ownership_checking::{BorrowSourceLoan, LoanKind};
        let state = flows.next.as_ref()?;
        let upstream = upstream?;
        let carrier = self.unit_expression(carrier);
        let producer = self.unit_expression(producer);
        let origin = LoanTarget::Place(root.clone());
        if upstream.target != origin || upstream.source.call() != producer {
            return None;
        }
        let fresh = self.loans.get(loan_start..)?;
        let unique = |call, argument| {
            let mut rows = fresh.iter().filter(|row| {
                row.call() == call
                    && row.argument() == argument
                    && row.kind() == LoanKind::Shared
                    && row.target() == &origin
            });
            let only = rows.next()?;
            rows.next().is_none().then_some(only.begin_span())
        };
        let outer = unique(carrier, producer)?;
        if unique(producer, upstream.source.argument())? != upstream.begin
            || outer == upstream.begin
        {
            return None;
        }
        let mut active = state
            .loans
            .iter()
            .filter(|loan| loan.owner == ActiveLoanOwner::Call(carrier));
        for span in [upstream.begin, outer] {
            let loan = active.next()?;
            if loan.origin != span
                || loan.kind != LoanKind::Shared
                || loan.reserved
                || loan.target != ActiveLoanTarget::Place(root.clone())
            {
                return None;
            }
        }
        if active.next().is_some() {
            return None;
        }
        Some([
            BorrowSourceLoan {
                call: carrier,
                argument: producer,
            },
            upstream.source,
        ])
    }
}

/// Match the actual function item through the canonical name and typed tables.
/// Members/local functions still report the same fail-closed diagnostic, but
/// never inherit an outer declaration or masquerade as a direct top-level one.
fn indexed_return_authority<'a>(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    typed: &'a CompilationUnitTypes,
    context: BorrowReturnContext,
    root: UnitSymbolId,
) -> Option<IndexedReturnAuthority<'a>> {
    let BorrowReturnContext { item, source } = context;
    let unit = item.source_unit();
    let index = names.index();
    if index.source_units().get(unit.index())?.source_id() != parsed.source_id()
        || source.symbol != Some(root)
        || root.source_unit() != unit
    {
        return None;
    }
    let Item::Function {
        name: NameMarker::Present(name),
        extension_receiver: None,
        form:
            FunctionForm::Explicit {
                result_source: Some(FunctionResultSource::Borrow(syntax)),
                type_ref,
                ..
            },
        ..
    } = parsed.ast().items().get(item.item()).ok()?.payload()
    else {
        return None;
    };
    let BorrowReturnSource::Parameter(NameMarker::Present(from)) = syntax.source else {
        return None;
    };
    if syntax.borrow_span != source.marker || *type_ref != source.type_ref {
        return None;
    }

    let declarations = index.declarations();
    // The index publishes declarations in source-unit order. A nested item
    // with the same spelling must not resolve to a different root.
    let start = declarations.partition_point(|row| row.source_unit().index() < unit.index());
    let mut exact = declarations[start..]
        .iter()
        .take_while(|row| row.source_unit() == unit)
        .filter(|row| {
            row.name_span() == *name
                && row.kind() == SymbolKind::Function
                && authored_item(parsed, row.root()) == Some(item.item())
        });
    let declaration = exact.next()?.id();
    if exact.next().is_some() {
        return None;
    }
    let signature = typed.signatures().declaration(declaration)?;
    let callable = signature.callable()?;
    let contract = callable.borrow_return()?;
    let BorrowReturnOrigin::Parameter(parameter) = contract.origin() else {
        return None;
    };
    let parameter = callable.parameters().get(parameter)?;
    if signature.declaration() != declaration
        || names.declaration_symbol(declaration) != Some(signature.symbol())
        || signature.symbol().source_unit() != unit
        || callable.target() != UnitCallableTarget::Declaration(declaration)
        || callable.name_span() != *name
        || callable.receiver().is_some()
        || !callable.has_body()
        || contract.marker_span() != source.marker
        || contract.source_span() != from
        || parameter.symbol() != Some(root)
        || parameter.mode() != ParameterMode::Borrow
        || Some(callable.return_type()) != typed.type_ref_type(UnitTypeRefId::new(unit, *type_ref))
    {
        return None;
    }
    Some(IndexedReturnAuthority {
        typed,
        item,
        declaration,
        declared_contract: contract,
    })
}

// Declaration roots include visibility/annotation wrappers, whereas check_item
// installs the actual function leaf beneath those wrappers.
pub(super) fn authored_item(parsed: &ParsedFile, mut root: ItemId) -> Option<ItemId> {
    loop {
        match parsed.ast().items().get(root).ok()?.payload() {
            Item::Modified { declaration, .. } => root = *declaration,
            _ => return Some(root),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::formed_tests::Fixture;
    use super::*;
    use crate::type_checking::check_compilation_unit_types;

    #[test]
    fn indexed_authority_binds_exact_source_item_and_body_analysis() {
        let body = "class Leaf(val label: String)\nclass Holder(val nested: Leaf)\nfun lens(borrow xs: List<Holder>, i: Int): borrow String from xs = xs[i].nested.label";
        let app = format!("package a\n{body}");
        let lib = format!(
            "package b\n{}",
            body.replacen("fun lens", "private fun lens", 1)
        );
        for sources in [
            [("a/lens.ko", app.as_str()), ("b/lens.ko", lib.as_str())],
            [("b/lens.ko", lib.as_str()), ("a/lens.ko", app.as_str())],
        ] {
            let fixture = Fixture::new(&sources);
            let names = fixture.names.names();
            let typed = fixture.typed.types();
            let parsed = &fixture.parsed[0];
            let item = authored_item(parsed, *parsed.roots().last().unwrap()).unwrap();
            let unit = fixture.source(0);
            let root = fixture.symbol(0, "xs");
            let Item::Function {
                parameters, form, ..
            } = parsed.ast().items().get(item).unwrap().payload()
            else {
                panic!("expected authored lens root");
            };
            let source =
                borrow_return_source(&fixture.sources, *form, parameters, None, |_| Some(root))
                    .unwrap();
            let context = BorrowReturnContext {
                item: UnitItemId::new(unit, item),
                source,
            };
            let authority = indexed_return_authority(names, parsed, typed, context, root)
                .expect("active authored declaration and exact shared parameter");
            assert_eq!(authority.item, context.item);
            assert_eq!(
                names.index().declarations()[authority.declaration.index()].source_unit(),
                unit
            );
            assert!(
                indexed_return_authority(names, &fixture.parsed[1], typed, context, root).is_none()
            );
            assert!(
                indexed_return_authority(names, parsed, typed, context, fixture.symbol(1, "xs"))
                    .is_none()
            );
            assert!(
                indexed_return_authority(
                    names,
                    parsed,
                    typed,
                    BorrowReturnContext {
                        item: UnitItemId::new(unit, parsed.roots()[0]),
                        source
                    },
                    root,
                )
                .is_none()
            );
            let rechecked = check_compilation_unit_types(
                &fixture.sources,
                &fixture.inputs(),
                &fixture.names,
                &fixture.environment,
            )
            .unwrap();
            assert!(authority.typed.is_same_analysis(typed));
            assert!(!authority.typed.is_same_analysis(&rechecked));
        }
    }
}
