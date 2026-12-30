//! Place、projection 与 Value delivery 的 source-qualified 所有权规则。

use crate::{
    ast::{ExpressionId, ItemId},
    diagnostic::{Diagnostic, Severity},
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{UnitValueDeliveryKind, UnitValueDeliverySource},
    parser::{Expression, Item, NameMarker, VariableKind},
    source::Span,
    type_checking::{
        Copyability, ExpressionCategory, NominalKind, RcOperationKind, UnitAggregateProjectionKind,
        UnitExpressionId, UnitTypeKind,
    },
};

use super::{
    AccessKind, Checker, OwnershipBindingKind, OwnershipCheckingError, State,
    UnitCallArgumentOwnershipContract, UnitOwnershipPlace, add_parameter_label, span_key,
};

/// A member's current ownership route, independent of its requested use.
pub(super) enum MemberPlaceRoute {
    Named(UnitOwnershipPlace),
    IndexedFieldNeedsProof(UnitExpressionId),
    Unrooted,
}

impl Checker<'_> {
    /// Classify the existing post-index frontier once for both checking and
    /// liveness. An indexed receiver is not evidence that its member can be
    /// read, borrowed, or retired as a named place.
    pub(super) fn member_place_route(
        &self,
        member: ExpressionId,
        receiver: ExpressionId,
    ) -> Result<MemberPlaceRoute, OwnershipCheckingError> {
        if let Some(place) = self.place(member)? {
            return Ok(MemberPlaceRoute::Named(place));
        }
        let member = self.unit_expression(member);
        if self.typed.aggregate_projection(member).is_some()
            && self.element_place_descriptor(receiver)?.is_some()
        {
            return Ok(MemberPlaceRoute::IndexedFieldNeedsProof(member));
        }
        Ok(MemberPlaceRoute::Unrooted)
    }

    /// Whether `expression` is a field projection chain whose receivers reach a
    /// sequential-container element place (`list[i].f`, `(list[i].a).b`). No
    /// named place represents a field after an index.
    pub(super) fn is_element_field_projection(
        &self,
        expression: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        Ok(self.projected_element(expression)?.is_some())
    }

    /// The element subscript reached by such a field projection chain.
    pub(super) fn projected_element(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        let mut current = expression;
        let mut projected = false;
        loop {
            match self.parsed.ast().expressions().get(current)?.payload() {
                Expression::Group { expression } => current = *expression,
                Expression::Member { .. } => {
                    let Some(projection) = self
                        .typed
                        .aggregate_projection(self.unit_expression(current))
                    else {
                        return Ok(None);
                    };
                    let crate::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) =
                        projection.receiver()
                    else {
                        return Ok(None);
                    };
                    if projection.kind() != UnitAggregateProjectionKind::Field
                        || receiver.source_unit() != self.source_unit
                    {
                        return Ok(None);
                    }
                    projected = true;
                    current = receiver.expression();
                }
                _ => {
                    return Ok(
                        (projected && self.element_place_descriptor(current)?.is_some())
                            .then_some(current),
                    );
                }
            }
        }
    }

    pub(super) fn is_move_only_variable(&self, symbol: UnitSymbolId) -> bool {
        if !matches!(
            self.symbol_kind(symbol),
            Some(
                SymbolKind::Variable
                    | SymbolKind::ValueParameter
                    | SymbolKind::LambdaParameter
                    | SymbolKind::ForBinding
                    | SymbolKind::DestructuringBinding
            )
        ) {
            return false;
        }
        if self
            .bindings
            .get(&symbol)
            .is_some_and(|binding| binding.kind() != OwnershipBindingKind::Owned)
        {
            return false;
        }
        self.typed
            .symbol_type(symbol)
            .is_some_and(|ty| self.typed.copyability(ty) == Copyability::MoveOnly)
    }

    pub(super) fn symbol_kind(&self, symbol: UnitSymbolId) -> Option<SymbolKind> {
        self.names
            .source_units()
            .get(symbol.source_unit().index())
            .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
            .map(|symbol| symbol.kind())
    }

    pub(super) fn symbol_span(&self, symbol: UnitSymbolId) -> Result<Span, OwnershipCheckingError> {
        self.names
            .source_units()
            .get(symbol.source_unit().index())
            .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
            .map(|symbol| symbol.span())
            .ok_or(OwnershipCheckingError::InvalidUnitSymbol {
                source_unit: symbol.source_unit().index(),
                symbol: symbol.symbol().index(),
            })
    }

    pub(super) fn mark_available(&self, marker: NameMarker, state: &mut State) {
        if let Some(symbol) = self.marker_symbol(marker) {
            state.moved.remove(symbol);
        }
    }

    pub(super) fn marker_symbol(&self, marker: NameMarker) -> Option<&UnitSymbolId> {
        let NameMarker::Present(span) = marker else {
            return None;
        };
        self.symbols_by_span.get(&span_key(span))
    }

    pub(super) fn reference_symbol(&self, span: Span) -> Option<UnitSymbolId> {
        self.references_by_span.get(&span_key(span)).copied()
    }

    pub(super) fn collect_mutability(&mut self, id: ItemId) -> Result<(), OwnershipCheckingError> {
        match self.parsed.ast().items().get(id)?.payload().clone() {
            Item::Error | Item::Constant { .. } | Item::Function { .. } | Item::Deinit { .. } => {}
            Item::Modified { declaration, .. } => self.collect_mutability(declaration)?,
            Item::Variable { kind, name, .. } => {
                if let Some(symbol) = self.marker_symbol(name).copied() {
                    self.variable_kinds.insert(symbol, kind);
                }
            }
            Item::Classifier(classifier) => {
                if let Some(body) = classifier.body {
                    for member in body.members {
                        self.collect_mutability(member)?;
                    }
                }
            }
            Item::Companion(companion) => {
                for member in companion.body.members {
                    self.collect_mutability(member)?;
                }
            }
        }
        Ok(())
    }

    /// Group forwards a checked constant value without creating another temporary owner.
    pub(super) fn constant_temporary_origin(
        &self,
        mut expression: ExpressionId,
    ) -> Option<(UnitExpressionId, crate::source::Span)> {
        loop {
            let node = self.parsed.ast().expressions().get(expression).ok()?;
            if self.is_constant_use(expression) {
                return Some((self.unit_expression(expression), node.span()));
            }
            let Expression::Group { expression: inner } = node.payload() else {
                return None;
            };
            expression = *inner;
        }
    }

    pub(super) fn value_delivery(
        &mut self,
        contract: UnitCallArgumentOwnershipContract,
        state: &mut State,
    ) -> Result<Option<(UnitValueDeliveryKind, UnitValueDeliverySource)>, OwnershipCheckingError>
    {
        let expression = contract.argument().expression();
        let Some(ty) = self.typed.expression_type(contract.argument()) else {
            return Err(OwnershipCheckingError::InvalidUnitArgumentType {
                source_unit: self.source_unit.index(),
                expression: expression.index(),
            });
        };
        if self.typed.is_diagnostic_error_type(ty) {
            return Ok(None);
        }
        if contract.category() == ExpressionCategory::Temporary {
            return Ok(Some((
                UnitValueDeliveryKind::Temporary,
                UnitValueDeliverySource::Temporary(
                    self.constant_temporary_origin(contract.argument().expression())
                        .map_or(contract.argument(), |(owner, _)| owner),
                ),
            )));
        }
        let kind = match self.typed.copyability(ty) {
            Copyability::Copyable => UnitValueDeliveryKind::Copy,
            Copyability::MoveOnly => UnitValueDeliveryKind::Move,
            Copyability::Error if self.typed.copyability_error_is_diagnostic(ty) => {
                return Ok(None);
            }
            Copyability::Unknown | Copyability::Error if self.typed.has_rejected_signatures() => {
                return Ok(None);
            }
            Copyability::Unknown | Copyability::Error => {
                return Err(OwnershipCheckingError::InvalidUnitArgumentType {
                    source_unit: self.source_unit.index(),
                    expression: expression.index(),
                });
            }
        };
        // 实参求值（`use_this`）已检查可用性、loan 与接收者模式，并登记整体移动。
        if self.expression_is_this(expression)?
            && let Some(receiver) = self.current_receiver
        {
            return Ok(Some((kind, UnitValueDeliverySource::This(receiver.owner))));
        }
        if let Some(receiver) = self.box_value_owner(expression)? {
            if kind == UnitValueDeliveryKind::Move {
                self.report_box_payload_move(
                    receiver,
                    contract.argument_span(),
                    contract.parameter_span(),
                )?;
                return Ok(None);
            }
            return Ok(Some((
                kind,
                UnitValueDeliverySource::BorrowedProjection {
                    owner: self.unit_expression(receiver),
                },
            )));
        }
        if let Some(receiver) = self.rc_value_receiver(expression)? {
            if kind == UnitValueDeliveryKind::Move {
                self.report_rc_payload_move(
                    receiver,
                    contract.argument_span(),
                    contract.parameter_span(),
                )?;
                return Ok(None);
            }
            return Ok(Some((
                kind,
                UnitValueDeliverySource::BorrowedProjection {
                    owner: self.unit_expression(receiver),
                },
            )));
        }
        if self.element_place_descriptor(expression)?.is_some() {
            if kind == UnitValueDeliveryKind::Move {
                let place = self.borrowed_operand_place(expression)?;
                if let Some(place) = &place
                    && !self.access_place(
                        place,
                        AccessKind::Move,
                        contract.argument_span(),
                        contract.parameter_span(),
                        state,
                    )?
                {
                    return Ok(None);
                }
                let mut diagnostic = Diagnostic::new(
                    self.sources,
                    Severity::Error,
                    self.codes.container_element_move,
                    "cannot move a non-Copyable element out of a sequential container",
                    contract.argument_span(),
                )?;
                if let Some(place) = place {
                    diagnostic.add_label(
                        self.sources,
                        self.symbol_span(place.root())?,
                        "container owner remains responsible for every initialized element",
                    )?;
                } else if let Some(owner) = self.temporary_element_owner(expression)? {
                    diagnostic.add_label(
                        self.sources,
                        self.parsed
                            .ast()
                            .expressions()
                            .get(owner.expression())?
                            .span(),
                        "temporary container owns every initialized element",
                    )?;
                }
                add_parameter_label(self.sources, &mut diagnostic, contract.parameter_span())?;
                self.diagnostics.push(diagnostic);
                return Ok(None);
            }
            if let Some(place) = self.borrowed_operand_place(expression)? {
                self.access_place(
                    &place,
                    AccessKind::Read,
                    contract.argument_span(),
                    contract.parameter_span(),
                    state,
                )?;
                return Ok(Some((kind, UnitValueDeliverySource::Place(place))));
            }
            if let Some(owner) = self.temporary_element_owner(expression)? {
                return Ok(Some((
                    kind,
                    UnitValueDeliverySource::BorrowedProjection { owner },
                )));
            }
        }
        let Some(place) = self.place(expression)? else {
            // `f(make().x)`：可复制字段从临时父对象复制出来，父对象仍按读取处清理。
            if kind == UnitValueDeliveryKind::Copy
                && let Some(owner) = self.temporary_field_owner(expression)?
            {
                return Ok(Some((
                    kind,
                    UnitValueDeliverySource::BorrowedProjection { owner },
                )));
            }
            // SPEC-1521：`f(xs.first().n)` 的字段在求值时已从借用结果复制出来。
            if kind == UnitValueDeliveryKind::Copy
                && let Some(call) = self.borrow_result_read(expression)?
            {
                return Ok(Some((
                    kind,
                    UnitValueDeliverySource::BorrowedProjection {
                        owner: self.unit_expression(call),
                    },
                )));
            }
            // SPEC-1380：求值时已按元素检查读取冲突，可复制字段复制后交付；MoveOnly 字段在求值时
            // 已报 L0136。
            if kind == UnitValueDeliveryKind::Copy
                && let Some(place) = self.element_field_place(expression)?
            {
                return Ok(Some((kind, UnitValueDeliverySource::Place(place))));
            }
            if self.is_element_field_projection(expression)? {
                // SPEC-0961: a temporary container has no proven element loan yet.
                let mut diagnostic = Diagnostic::new(
                    self.sources,
                    Severity::Error,
                    crate::diagnostic::codes::catalog()?
                        .resolve(crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW)?,
                    "passing a field of a container element by value is not yet supported",
                    contract.argument_span(),
                )?;
                add_parameter_label(self.sources, &mut diagnostic, contract.parameter_span())?;
                self.diagnostics.push(diagnostic);
                return Ok(None);
            }
            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                source_unit: self.source_unit.index(),
                expression: expression.index(),
            });
        };
        Ok(Some((kind, UnitValueDeliverySource::Place(place))))
    }

    pub(super) fn loan_place(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitOwnershipPlace>, OwnershipCheckingError> {
        // Only the typed range receiver projection can lend this element. Do not
        // turn it into a general addressable, movable or mutable container place.
        let id = self.unit_expression(expression);
        if let Some(range) = self.typed.range_element_place(id)
            && range.expression() == id
            && range.receiver().source_unit() == self.source_unit
            && range.index().source_unit() == self.source_unit
            && self.is_this_receiver(range.receiver().expression())?
            && let Some(mut place) = self.place(range.receiver().expression())?
        {
            let index = crate::ownership_checking::element_index::element_index_identity(
                self.sources,
                self.parsed,
                range.index().expression(),
            )?;
            place.push_element(index);
            return Ok(Some(place));
        }
        if let Some(receiver) = self.box_value_owner(expression)? {
            return self.loan_place(receiver);
        }
        if let Some(receiver) = self.rc_value_receiver(expression)? {
            return self.place(receiver);
        }
        self.borrowed_operand_place(expression)
    }

    /// Follow only typed projections to the Box whose storage backs this view.
    pub(super) fn box_value_owner(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        let id = self.unit_expression(expression);
        let next = if let Some(receiver) = self.typed.box_value_receiver(id) {
            Some((receiver, true))
        } else {
            match self.parsed.ast().expressions().get(expression)?.payload() {
                Expression::Group { expression } => return self.box_value_owner(*expression),
                Expression::Member { .. } => {
                    self.typed.aggregate_projection(id).and_then(|projection| {
                        match projection.receiver() {
                            crate::type_checking::UnitAggregateProjectionReceiver::Expression(
                                receiver,
                            ) => Some((receiver, false)),
                            crate::type_checking::UnitAggregateProjectionReceiver::This(_) => None,
                        }
                    })
                }
                Expression::Index { .. } => self
                    .typed
                    .element_place(id)
                    .map(|projection| (projection.receiver(), false)),
                _ => None,
            }
        };
        let Some((receiver, box_value)) = next else {
            return Ok(None);
        };
        if receiver.source_unit() != self.source_unit {
            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                source_unit: self.source_unit.index(),
                expression: expression.index(),
            });
        }
        let receiver = receiver.expression();
        Ok(self
            .box_value_owner(receiver)?
            .or_else(|| box_value.then_some(receiver)))
    }

    pub(super) fn report_box_payload_move(
        &mut self,
        receiver: ExpressionId,
        span: Span,
        parameter_span: Option<Span>,
    ) -> Result<(), OwnershipCheckingError> {
        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            self.codes.partial_move,
            "cannot move a non-Copyable payload out of Box.value",
            span,
        )?;
        diagnostic.add_label(
            self.sources,
            self.parsed.ast().expressions().get(receiver)?.span(),
            "Box retains ownership of the payload",
        )?;
        add_parameter_label(self.sources, &mut diagnostic, parameter_span)?;
        self.diagnostics.push(diagnostic);
        Ok(())
    }

    /// Check a deferred Box call on the actual normal operand edge without
    /// exporting a Unit loan or treating the payload as an assignable place.
    pub(super) fn hold_deferred_box_argument(
        &mut self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        state: &mut State,
    ) -> Result<Option<super::super::UnitBoxSharedArgumentFact>, OwnershipCheckingError> {
        let ordinary = self.typed.typed_box_shared_call(call);
        let Some((declaration, selected)) =
            ordinary.or_else(|| self.typed.deferred_box_shared_call(call))
        else {
            return Ok(None);
        };
        if selected != argument {
            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                source_unit: call.source_unit().index(),
                expression: argument.expression().index(),
            });
        }
        let Some((receiver, payload)) = self.typed.box_payload_projection(argument) else {
            return Ok(None);
        };
        let Some(place) = self.place(receiver.expression())? else {
            // Unproven backing storage remains deferred; never synthesize a
            // temporary owner or a payload place from the member spelling.
            return Ok(None);
        };
        let canonical = self.canonical_borrow_place(&place, state);
        if place.as_field_path().is_none()
            || canonical.as_field_path().is_none()
            || (ordinary.is_some()
                && (place != canonical || place.as_field_path().is_none_or(|path| path.len() != 1)))
        {
            return Ok(None);
        }
        let span = self
            .parsed
            .ast()
            .expressions()
            .get(argument.expression())?
            .span();
        if self.access_place(&place, AccessKind::SharedLoan, span, None, state)? {
            state.loans.push(super::ActiveLoan {
                owner: super::ActiveLoanOwner::Call(call),
                target: super::ActiveLoanTarget::Place(canonical.clone()),
                kind: super::LoanKind::Shared,
                reserved: false,
                origin: span,
            });
            return Ok(Some(super::super::UnitBoxSharedArgumentFact {
                call,
                argument,
                receiver,
                declaration,
                payload,
                backing: canonical,
                ordinary: ordinary.is_some(),
            }));
        }
        Ok(None)
    }
    pub(super) fn report_rc_payload_move(
        &mut self,
        receiver: ExpressionId,
        span: crate::source::Span,
        parameter_span: Option<crate::source::Span>,
    ) -> Result<(), OwnershipCheckingError> {
        let mut diagnostic = Diagnostic::new(
            self.sources,
            Severity::Error,
            self.codes.partial_move,
            "cannot move a non-Copyable payload out of Rc",
            span,
        )?;
        diagnostic.add_label(
            self.sources,
            self.parsed.ast().expressions().get(receiver)?.span(),
            "Rc owner remains responsible for the payload",
        )?;
        add_parameter_label(self.sources, &mut diagnostic, parameter_span)?;
        self.diagnostics.push(diagnostic);
        Ok(())
    }

    pub(super) fn rc_value_receiver(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<ExpressionId>, OwnershipCheckingError> {
        if let Some(operation) = self.typed.rc_operation(self.unit_expression(expression))
            && operation.kind() == RcOperationKind::Value
        {
            if operation.receiver().source_unit() != self.source_unit {
                return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                    source_unit: self.source_unit.index(),
                    expression: expression.index(),
                });
            }
            let receiver = operation.receiver().expression();
            return Ok(Some(self.rc_value_receiver(receiver)?.unwrap_or(receiver)));
        }
        match self.parsed.ast().expressions().get(expression)?.payload() {
            Expression::Group { expression } => self.rc_value_receiver(*expression),
            Expression::Member { .. } => {
                let id = self.unit_expression(expression);
                let Some(projection) = self.typed.aggregate_projection(id).filter(|projection| {
                    projection.expression() == id
                        && projection.kind() == UnitAggregateProjectionKind::Field
                }) else {
                    return Ok(None);
                };
                let crate::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) =
                    projection.receiver()
                else {
                    return Ok(None);
                };
                if receiver.source_unit() != self.source_unit {
                    return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                        source_unit: self.source_unit.index(),
                        expression: expression.index(),
                    });
                }
                self.rc_value_receiver(receiver.expression())
            }
            _ => Ok(None),
        }
    }

    pub(super) fn element_place_descriptor(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<crate::type_checking::UnitElementPlaceDescriptor>, OwnershipCheckingError>
    {
        if let Some(descriptor) = self.typed.element_place(self.unit_expression(expression)) {
            return Ok(Some(descriptor));
        }
        // Copyable 元素按 `List` 的规则取得副本；MoveOnly 元素仍只有就地借用（见 `element_read`）。
        if let Some(range) = self
            .typed
            .range_element_place(self.unit_expression(expression))
            && self.typed.copyability(range.element_type()) == Copyability::Copyable
        {
            return Ok(Some(range.as_list_element()));
        }
        match self.parsed.ast().expressions().get(expression)?.payload() {
            Expression::Group { expression } => self.element_place_descriptor(*expression),
            _ => Ok(None),
        }
    }

    /// Return the qualified address operands before ownership performs any
    /// receiver or index effects. A descriptor is not permission to load an
    /// element or to keep an element-backed field alive after the load.
    pub(super) fn qualified_element_address(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<crate::type_checking::UnitElementPlaceDescriptor>, OwnershipCheckingError>
    {
        let Some(descriptor) = self.element_place_descriptor(expression)? else {
            return Ok(None);
        };
        if descriptor.receiver().source_unit() != self.source_unit
            || descriptor.index().source_unit() != self.source_unit
        {
            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                source_unit: self.source_unit.index(),
                expression: expression.index(),
            });
        }
        Ok(Some(descriptor))
    }

    pub(super) fn temporary_element_owner(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitExpressionId>, OwnershipCheckingError> {
        let Some(descriptor) = self.element_place_descriptor(expression)? else {
            return Ok(None);
        };
        let receiver = descriptor.receiver();
        if receiver.source_unit() != self.source_unit {
            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                source_unit: self.source_unit.index(),
                expression: expression.index(),
            });
        }
        if let Some(owner) = self.temporary_expression_origin(receiver.expression())? {
            Ok(Some(owner))
        } else {
            // Nested element views keep the original backing owner, not the intermediate element.
            self.temporary_element_owner(receiver.expression())
        }
    }

    pub(super) fn temporary_projection_owner(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitExpressionId>, OwnershipCheckingError> {
        if let Expression::Group { expression } =
            self.parsed.ast().expressions().get(expression)?.payload()
        {
            return self.temporary_projection_owner(*expression);
        }
        if let Some(owner) = self.temporary_rc_payload_owner(expression)? {
            return Ok(Some(owner));
        }
        if let Some(owner) = self.temporary_box_payload_owner(expression)? {
            return Ok(Some(owner));
        }
        if let Some(projection) = self
            .typed
            .aggregate_projection(self.unit_expression(expression))
            && let crate::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) =
                projection.receiver()
        {
            return Ok(self
                .temporary_expression_origin(receiver.expression())?
                .or(self.temporary_projection_owner(receiver.expression())?));
        }
        self.temporary_element_owner(expression)
    }

    pub(super) fn temporary_box_payload_owner(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitExpressionId>, OwnershipCheckingError> {
        let Some(receiver) = self.box_value_owner(expression)? else {
            return Ok(None);
        };
        Ok(self
            .temporary_expression_origin(receiver)?
            .or(self.temporary_projection_owner(receiver)?))
    }

    pub(super) fn temporary_rc_payload_owner(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitExpressionId>, OwnershipCheckingError> {
        match self.rc_value_receiver(expression)? {
            Some(receiver) => self.temporary_expression_origin(receiver),
            None => Ok(None),
        }
    }

    /// Resolve only Field/Group chains to their evaluated temporary parent.
    /// Other projection families keep their own lifetime and continuation contracts.
    pub(super) fn temporary_field_owner(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitExpressionId>, OwnershipCheckingError> {
        if let Expression::Group { expression } =
            self.parsed.ast().expressions().get(expression)?.payload()
        {
            return self.temporary_field_owner(*expression);
        }
        let argument = self.unit_expression(expression);
        let Some(projection) = self.typed.aggregate_projection(argument) else {
            return Ok(None);
        };
        if projection.expression() != argument
            || projection.kind() != UnitAggregateProjectionKind::Field
        {
            return Ok(None);
        }
        let crate::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) =
            projection.receiver()
        else {
            return Ok(None);
        };
        if receiver.source_unit() != self.source_unit {
            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                source_unit: self.source_unit.index(),
                expression: expression.index(),
            });
        }
        if self.borrow_result_call(receiver.expression()).is_some()
            || self.range_use(receiver.expression()).is_some()
        {
            return Ok(None);
        }
        if let Some(owner) = self.temporary_expression_origin(receiver.expression())? {
            return Ok(Some(owner));
        }
        self.temporary_field_owner(receiver.expression())
    }

    pub(super) fn temporary_expression_origin(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitExpressionId>, OwnershipCheckingError> {
        if let Some((owner, _)) = self.constant_temporary_origin(expression) {
            return Ok(Some(owner));
        }
        let unit = self.unit_expression(expression);
        if self.typed.expression_category(unit) == Some(ExpressionCategory::Temporary) {
            return Ok(Some(unit));
        }
        match self.parsed.ast().expressions().get(expression)?.payload() {
            Expression::Group { expression } => self.temporary_expression_origin(*expression),
            _ => Ok(None),
        }
    }

    pub(super) fn place(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<UnitOwnershipPlace>, OwnershipCheckingError> {
        let node = self.parsed.ast().expressions().get(expression)?;
        match node.payload() {
            Expression::Name | Expression::This => Ok(self
                .reference_symbol(node.span())
                .filter(|symbol| self.is_place_symbol(*symbol))
                .or_else(|| self.implicit_payload(expression))
                .map(|symbol| UnitOwnershipPlace::new(symbol, Vec::new()))),
            Expression::Group { expression } => self.place(*expression),
            Expression::Member { .. } => {
                let Some(projection) = self
                    .typed
                    .aggregate_projection(self.unit_expression(expression))
                else {
                    return Ok(None);
                };
                if projection.kind() != UnitAggregateProjectionKind::Field {
                    return Ok(None);
                }
                match projection.receiver() {
                    crate::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) => {
                        if receiver.source_unit() != self.source_unit {
                            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                                source_unit: self.source_unit.index(),
                                expression: expression.index(),
                            });
                        }
                        if self.is_this_receiver(receiver.expression())? {
                            return Ok(Some(UnitOwnershipPlace::new(
                                projection.field(),
                                Vec::new(),
                            )));
                        }
                        let Some(mut place) = self.place(receiver.expression())? else {
                            return Ok(None);
                        };
                        Ok(place.push_field(projection.field()).then_some(place))
                    }
                    crate::type_checking::UnitAggregateProjectionReceiver::This(_) => Ok(Some(
                        UnitOwnershipPlace::new(projection.field(), Vec::new()),
                    )),
                }
            }
            Expression::Index { .. } => {
                let Some(descriptor) = self.qualified_element_address(expression)? else {
                    return Ok(None);
                };
                let Some(mut place) = self.place(descriptor.receiver().expression())? else {
                    return Ok(None);
                };
                let index = crate::ownership_checking::element_index::element_index_identity(
                    self.sources,
                    self.parsed,
                    descriptor.index().expression(),
                )?;
                place.push_element(index);
                Ok(Some(place))
            }
            _ => Ok(None),
        }
    }

    /// 枚举成员内省略 `this` 的 case 载荷；名称阶段只留候选，字段身份取自类型检查，
    /// 与 `this.item` 是同一位置。
    fn implicit_payload(&self, name: ExpressionId) -> Option<UnitSymbolId> {
        let projection = self
            .typed
            .aggregate_projection(self.unit_expression(name))?;
        (projection.kind() == UnitAggregateProjectionKind::Field
            && matches!(
                projection.receiver(),
                crate::type_checking::UnitAggregateProjectionReceiver::This(_)
            ))
        .then(|| projection.field())
    }

    pub(super) fn is_mutable_place(
        &self,
        expression: ExpressionId,
    ) -> Result<bool, OwnershipCheckingError> {
        if self.box_value_owner(expression)?.is_some() {
            return Ok(false);
        }
        let node = self.parsed.ast().expressions().get(expression)?;
        match node.payload() {
            Expression::This => {
                if let Some(symbol) = self.reference_symbol(node.span()) {
                    return Ok(self.bindings.get(&symbol).map(|binding| binding.kind())
                        == Some(OwnershipBindingKind::Exclusive));
                }
                Ok(self.current_receiver.is_some_and(|receiver| {
                    receiver.mode == crate::type_checking::ParameterMode::Inout
                }))
            }
            Expression::Name => {
                let Some(symbol) = self.reference_symbol(node.span()) else {
                    return Ok(false);
                };
                if self.symbol_kind(symbol) == Some(crate::name_resolution::SymbolKind::Field) {
                    return Ok(self.field_kinds.get(&symbol) == Some(&VariableKind::Var)
                        && self.current_receiver.is_some_and(|receiver| {
                            receiver.mode == crate::type_checking::ParameterMode::Inout
                        }));
                }
                if self.bindings.get(&symbol).map(|binding| binding.kind())
                    == Some(OwnershipBindingKind::Exclusive)
                {
                    return Ok(true);
                }
                Ok(self.variable_kinds.get(&symbol) == Some(&VariableKind::Var))
            }
            Expression::Group { expression } => self.is_mutable_place(*expression),
            Expression::Member { .. } => {
                if self.rc_value_receiver(expression)?.is_some() {
                    return Ok(false);
                }
                let Some(projection) = self
                    .typed
                    .aggregate_projection(self.unit_expression(expression))
                else {
                    return Ok(false);
                };
                if projection.kind() != UnitAggregateProjectionKind::Field
                    || self.field_kinds.get(&projection.field()) != Some(&VariableKind::Var)
                {
                    return Ok(false);
                }
                let crate::type_checking::UnitAggregateProjectionReceiver::Expression(receiver) =
                    projection.receiver()
                else {
                    return Ok(self.current_receiver.is_some_and(|receiver| {
                        receiver.mode == crate::type_checking::ParameterMode::Inout
                    }));
                };
                if receiver.source_unit() != self.source_unit {
                    return Ok(false);
                }
                if self.is_this_receiver(receiver.expression())? {
                    return Ok(self.current_receiver.is_some_and(|receiver| {
                        receiver.mode == crate::type_checking::ParameterMode::Inout
                    }));
                }
                // 元素里的字段：class 字段也只有在元素可独占时才可写。
                if let Some(element) = self.projected_element(expression)? {
                    return Ok(self.is_mutable_element(element)?
                        && (self
                            .element_place_descriptor(receiver.expression())?
                            .is_some()
                            || self.expression_nominal_kind(receiver.expression())
                                == Some(NominalKind::Class)
                            || self.is_mutable_place(receiver.expression())?));
                }
                if self.expression_nominal_kind(receiver.expression()) == Some(NominalKind::Class) {
                    let Some(place) = self.place(receiver.expression())? else {
                        return Ok(false);
                    };
                    return Ok(self
                        .bindings
                        .get(&place.root())
                        .map(|binding| binding.kind())
                        != Some(OwnershipBindingKind::Shared));
                }
                self.is_mutable_place(receiver.expression())
            }
            Expression::Index { .. } => {
                let Some(descriptor) = self.element_place_descriptor(expression)? else {
                    return Ok(false);
                };
                if !descriptor.is_mutable() || !self.elements_allow_exclusive(expression)? {
                    return Ok(false);
                }
                let Some(place) = self.borrowed_operand_place(expression)? else {
                    return Ok(self.temporary_element_owner(expression)?.is_some());
                };
                Ok(self
                    .bindings
                    .get(&place.root())
                    .map(|binding| binding.kind())
                    != Some(OwnershipBindingKind::Shared))
            }
            _ => Ok(false),
        }
    }

    pub(super) fn expression_nominal_kind(&self, expression: ExpressionId) -> Option<NominalKind> {
        let mut ty = self
            .typed
            .expression_type(self.unit_expression(expression))?;
        while let UnitTypeKind::Nullable(inner) = self.typed.types().get(ty)? {
            ty = *inner;
        }
        let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(ty)? else {
            return None;
        };
        self.typed
            .signatures()
            .declaration(*declaration)?
            .nominal()
            .map(|nominal| nominal.kind())
    }

    fn is_this_receiver(&self, expression: ExpressionId) -> Result<bool, OwnershipCheckingError> {
        match self.parsed.ast().expressions().get(expression)?.payload() {
            Expression::This => Ok(true),
            Expression::Group { expression } => self.is_this_receiver(*expression),
            _ => Ok(false),
        }
    }
}
