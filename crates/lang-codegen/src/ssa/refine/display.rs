//! Shared Display receiver and layout queries for refine admission and construction.

use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        OwnershipBindingKind, UnitReceiverOwnershipFact, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    type_checking::{
        BuiltinType, Copyability, NominalKind, UnitAggregateProjectionDescriptor,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitCallDescriptor,
        UnitCallReceiverOrigin, UnitCallTarget, UnitCallableTarget, UnitDisplayTarget,
        UnitExpressionId, UnitTypeId, UnitTypeKind,
    },
};

use super::RefineInputs;

enum ResultCaseScope {
    Err,
    Ok,
    Both,
}

#[derive(Clone, Copy)]
enum ResultCarrierRead {
    ExistingContract,
    ActiveLocalValueWithInactiveString,
    ActiveCopyablePayload,
}

impl RefineInputs<'_> {
    pub(super) fn shared_display_receiver(
        &self,
        call: UnitExpressionId,
        operand: UnitExpressionId,
    ) -> Option<&UnitReceiverOwnershipTarget> {
        let descriptor = self.typed.call(call)?;
        let receiver = descriptor.receiver()?;
        let fact = self.owned.receiver_fact(call)?;
        (descriptor.is_display_requirement()
            && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
            && fact.source() == UnitCallReceiverOrigin::Expression(operand)
            && fact.receiver_type() == receiver.ty())
        .then_some(fact.target())
    }

    /// The explicit Display receiver borrows exactly the active Err field.
    pub(super) fn shared_result_display_field(
        &self,
        call: &UnitCallDescriptor,
        fact: &UnitReceiverOwnershipFact,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        let receiver = call.receiver()?;
        let UnitCallReceiverOrigin::Expression(operand) = receiver.origin() else {
            return None;
        };
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        if fact.call() != call.expression()
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.source() != receiver.origin()
            || fact.receiver_type() != receiver.ty()
            || operand.source_unit() != self.source_unit
        {
            return None;
        }
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let field = self.typed.aggregate_projection(UnitExpressionId::new(
            self.source_unit,
            ungroup(operand.expression())?,
        ))?;
        let UnitAggregateProjectionReceiver::Expression(parent) = field.receiver() else {
            return None;
        };
        let UnitTypeKind::EnumCase { root, case } = self
            .typed
            .types()
            .get(self.typed.expression_type(parent)?)?
        else {
            return None;
        };
        let carrier = self.concrete(*root)?;
        let display = self.typed.process_result_display(self.names, carrier)?;
        let UnitDisplayTarget::Requirement(requirement) = display.target else {
            return None;
        };
        let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(carrier)? else {
            return None;
        };
        let cases = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .enum_cases();
        let active_case = cases.get(display.err_variant)?;
        let [payload] = active_case.payloads() else {
            return None;
        };
        if field.kind() != UnitAggregateProjectionKind::Field
            || active_case.type_symbol() != *case
            || payload.symbol() != field.field()
            || self.concrete(receiver.ty()) != Some(display.error)
            || self.concrete(field.ty()) != Some(display.error)
            || parent.source_unit() != self.source_unit
            || place.fields() != [field.field()]
            || !place.elements().is_empty()
        {
            return None;
        }
        let UnitCallTarget::Symbol(target) = call.target() else {
            return None;
        };
        let target = UnitCallableTarget::Symbol(target);
        if target != requirement {
            let UnitTypeKind::Nominal { declaration, .. } =
                self.typed.types().get(display.error)?
            else {
                return None;
            };
            let nominal = self
                .typed
                .signatures()
                .declaration(*declaration)?
                .nominal()?;
            if !nominal.static_dispatch_overrides().iter().any(|witness| {
                witness.requirement() == requirement && witness.implementation() == target
            }) {
                return None;
            }
        }
        let owner = self
            .parsed
            .ast()
            .expressions()
            .get(ungroup(parent.expression())?)
            .ok()?;
        let span = owner.span();
        (matches!(owner.payload(), Expression::Name)
            && self.references.get(&(span.start(), span.end())) == Some(&place.root()))
        .then_some(field)
    }

    /// Matches a direct Display call to one stable field of a named value class.
    pub(super) fn shared_value_field_display_receiver(
        &self,
        call: &UnitCallDescriptor,
        fact: &UnitReceiverOwnershipFact,
    ) -> Option<()> {
        let receiver = call.receiver()?;
        let UnitCallReceiverOrigin::Expression(operand) = receiver.origin() else {
            return None;
        };
        let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
            return None;
        };
        if fact.call() != call.expression()
            || fact.source() != receiver.origin()
            || fact.receiver_type() != receiver.ty()
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || operand.source_unit() != self.source_unit
        {
            return None;
        }

        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let field = self.typed.aggregate_projection(UnitExpressionId::new(
            self.source_unit,
            ungroup(operand.expression())?,
        ))?;
        let UnitAggregateProjectionReceiver::Expression(parent) = field.receiver() else {
            return None;
        };
        let receiver_type = self.concrete(receiver.ty())?;
        if field.kind() != UnitAggregateProjectionKind::Field
            || self.concrete(field.ty())? != receiver_type
            || parent.source_unit() != self.source_unit
            || place.as_field_path() != Some(&[field.field()])
        {
            return None;
        }

        let UnitTypeKind::Nominal {
            declaration: parent_decl,
            arguments: parent_args,
        } = self
            .typed
            .types()
            .get(self.concrete(self.typed.expression_type(parent)?)?)?
        else {
            return None;
        };
        let parent_type = self
            .typed
            .signatures()
            .declaration(*parent_decl)?
            .nominal()?;
        if parent_type.kind() != NominalKind::ValueClass || !parent_args.is_empty() {
            return None;
        }

        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.typed.types().get(receiver_type)?
        else {
            return None;
        };
        if !arguments.is_empty() {
            return None;
        }
        let UnitDisplayTarget::Requirement(requirement) = self
            .typed
            .concrete_display_target(self.names, receiver_type)?
        else {
            return None;
        };
        let UnitCallTarget::Symbol(symbol) = call.target() else {
            return None;
        };
        let target = UnitCallableTarget::Symbol(symbol);
        let nominal = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        if target != requirement
            && !nominal.static_dispatch_overrides().iter().any(|witness| {
                witness.requirement() == requirement && witness.implementation() == target
            })
        {
            return None;
        }

        let owner = self
            .parsed
            .ast()
            .expressions()
            .get(ungroup(parent.expression())?)
            .ok()?;
        let span = owner.span();
        (matches!(owner.payload(), Expression::Name)
            && self.references.get(&(span.start(), span.end())) == Some(&place.root()))
        .then_some(())
    }

    /// A refined enum binding is read from its existing enum storage.
    pub(super) fn display_receiver_type(
        &self,
        operand: UnitExpressionId,
    ) -> Option<(UnitTypeId, bool)> {
        let ty = self.typed.expression_type(operand)?;
        let (layout, enum_case) = match self.typed.types().get(ty)? {
            UnitTypeKind::EnumCase { root, .. } => (*root, true),
            _ => (ty, false),
        };
        self.concrete(layout).map(|ty| (ty, enum_case))
    }

    /// A named owner of the standard Result, narrowed to its declared Err payload.
    pub(super) fn owned_result_error_display_payload(
        &self,
        operand: UnitExpressionId,
        ty: UnitTypeId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        self.owned_result_payload(operand, ty, Copyability::MoveOnly, ResultCaseScope::Err)
            .map(|(projection, _)| projection)
    }

    /// An active class payload in a named owned local, read without moving it.
    pub(super) fn owned_local_result_class_payload(
        &self,
        operand: UnitExpressionId,
        ty: UnitTypeId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        let (projection, symbol) =
            self.owned_result_payload(operand, ty, Copyability::MoveOnly, ResultCaseScope::Both)?;
        let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(ty)? else {
            return None;
        };
        (self
            .owned
            .formed_owned_locals()
            .binary_search(&symbol)
            .is_ok()
            && self
                .typed
                .signatures()
                .declaration(*declaration)?
                .nominal()?
                .kind()
                == NominalKind::Class)
            .then_some(projection)
    }

    /// 具名 owned 局部 `Result` 的活动 `String?` 载荷；判空时借用 case 载荷字段而不移出。
    pub(super) fn owned_local_result_nullable_string_payload(
        &self,
        operand: UnitExpressionId,
        ty: UnitTypeId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        if !self.is_nullable_string(ty) {
            return None;
        }
        self.owned_result_payload(operand, ty, Copyability::MoveOnly, ResultCaseScope::Both)
            .map(|(projection, _)| projection)
    }

    /// One concrete Copyable inline value-class snapshot from an active owned local Ok.
    pub(super) fn owned_local_result_success_value_class(
        &self,
        operand: UnitExpressionId,
        ty: UnitTypeId,
    ) -> bool {
        self.owned_local_result_value_class_with(
            operand,
            ty,
            ResultCaseScope::Ok,
            ResultCarrierRead::ActiveLocalValueWithInactiveString,
        )
    }

    /// One concrete Copyable inline value-class snapshot from an active owned local Err.
    pub(super) fn owned_local_result_error_value_class(
        &self,
        operand: UnitExpressionId,
        ty: UnitTypeId,
    ) -> bool {
        self.owned_local_result_value_class_with(
            operand,
            ty,
            ResultCaseScope::Err,
            ResultCarrierRead::ActiveLocalValueWithInactiveString,
        )
    }

    /// Explicitly copy only the active, Copyable inline payload. The owned
    /// Result may be MoveOnly because its other variant contains a resource.
    pub(super) fn owned_local_result_success_value_class_payload_read(
        &self,
        operand: UnitExpressionId,
        ty: UnitTypeId,
    ) -> bool {
        self.owned_local_result_value_class_with(
            operand,
            ty,
            ResultCaseScope::Ok,
            ResultCarrierRead::ActiveCopyablePayload,
        )
    }

    fn owned_local_result_value_class_with(
        &self,
        operand: UnitExpressionId,
        ty: UnitTypeId,
        cases: ResultCaseScope,
        carrier_read: ResultCarrierRead,
    ) -> bool {
        let Some((_, symbol)) = self.owned_result_payload_with(
            operand,
            ty,
            Copyability::Copyable,
            cases,
            carrier_read,
        ) else {
            return false;
        };
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.typed.types().get(ty)
        else {
            return false;
        };
        arguments.is_empty()
            && self
                .owned
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_ok()
            && self
                .typed
                .signatures()
                .declaration(*declaration)
                .and_then(|signature| signature.nominal())
                .is_some_and(|nominal| nominal.kind() == NominalKind::ValueClass)
    }

    fn owned_result_payload(
        &self,
        operand: UnitExpressionId,
        ty: UnitTypeId,
        copyability: Copyability,
        cases: ResultCaseScope,
    ) -> Option<(UnitAggregateProjectionDescriptor, UnitSymbolId)> {
        self.owned_result_payload_with(
            operand,
            ty,
            copyability,
            cases,
            ResultCarrierRead::ExistingContract,
        )
    }

    fn owned_result_payload_with(
        &self,
        operand: UnitExpressionId,
        ty: UnitTypeId,
        copyability: Copyability,
        cases: ResultCaseScope,
        carrier_read: ResultCarrierRead,
    ) -> Option<(UnitAggregateProjectionDescriptor, UnitSymbolId)> {
        let types = self.typed.types();
        // 载荷为具名类型，或 nullable String（判空经字段借用读取，见 SPEC-0945）。
        let scope_ok = match carrier_read {
            ResultCarrierRead::ExistingContract => true,
            ResultCarrierRead::ActiveCopyablePayload => {
                copyability == Copyability::Copyable && matches!(cases, ResultCaseScope::Ok)
            }
            ResultCarrierRead::ActiveLocalValueWithInactiveString => {
                copyability == Copyability::Copyable
                    && matches!(cases, ResultCaseScope::Ok | ResultCaseScope::Err)
            }
        };
        if !scope_ok
            || operand.source_unit() != self.source_unit
            || !(matches!(types.get(ty), Some(UnitTypeKind::Nominal { .. }))
                || self.is_nullable_string(ty))
            || self.typed.copyability(ty) != copyability
        {
            return None;
        }
        let projection = self.typed.aggregate_projection(operand)?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if projection.kind() != UnitAggregateProjectionKind::Field
            || projection.expression() != operand
            || self.concrete(projection.ty()) != Some(ty)
            || receiver.source_unit() != self.source_unit
        {
            return None;
        }
        let UnitTypeKind::EnumCase { root, case } =
            types.get(self.typed.expression_type(receiver)?)?
        else {
            return None;
        };
        let carrier = self.concrete(*root)?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = types.get(carrier)?
        else {
            return None;
        };
        let [success, error] = arguments.as_slice() else {
            return None;
        };
        let carrier_copyability = self.typed.copyability(carrier);
        // Only the C4 local-Ok/Err snapshot accepts an inactive String here.
        // The C9 policy is reached solely by the explicit Copyable enum-field route.
        let inactive = match cases {
            ResultCaseScope::Ok | ResultCaseScope::Both => *error,
            ResultCaseScope::Err => *success,
        };
        let inactive_string = matches!(
            carrier_read,
            ResultCarrierRead::ActiveLocalValueWithInactiveString
        ) && carrier_copyability == Copyability::MoveOnly
            && matches!(
                types.get(inactive),
                Some(UnitTypeKind::Builtin(BuiltinType::String))
            );
        let admits_noncopyable_carrier =
            inactive_string || matches!(carrier_read, ResultCarrierRead::ActiveCopyablePayload);
        if Some(*declaration) != self.names.builtin_result_declaration()
            || (copyability == Copyability::Copyable
                && carrier_copyability != Copyability::Copyable
                && !admits_noncopyable_carrier)
        {
            return None;
        }
        let variant = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .enum_cases()
            .iter()
            .find(|variant| variant.type_symbol() == *case)?;
        let selected = match (variant.name(), cases) {
            ("Ok", ResultCaseScope::Ok | ResultCaseScope::Both) => *success,
            ("Err", ResultCaseScope::Err | ResultCaseScope::Both) => *error,
            _ => return None,
        };
        if selected != ty {
            return None;
        }
        let [field] = variant.payloads() else {
            return None;
        };
        let owner = crate::ssa::borrow_result_support::ungroup(
            self.parsed,
            receiver.expression(),
            self.span,
        )
        .ok()?;
        let owner = self.parsed.ast().expressions().get(owner).ok()?;
        let span = owner.span();
        let symbol = *self.references.get(&(span.start(), span.end()))?;
        (field.symbol() == projection.field()
            && matches!(owner.payload(), Expression::Name)
            && self.concrete(self.typed.symbol_type(symbol)?) == Some(carrier)
            && (!inactive_string
                || self
                    .owned
                    .formed_owned_locals()
                    .binary_search(&symbol)
                    .is_ok())
            && (self.owned.binding_kind(symbol) == Some(OwnershipBindingKind::Owned)
                || self
                    .owned
                    .formed_owned_locals()
                    .binary_search(&symbol)
                    .is_ok()))
        .then_some((projection, symbol))
    }

    /// An active field using the existing Copyable enum projection path.
    pub(super) fn copyable_enum_display_payload(
        &self,
        operand: UnitExpressionId,
        ty: UnitTypeId,
    ) -> bool {
        let types = self.typed.types();
        let Some(UnitTypeKind::Nominal {
            declaration: payload,
            arguments: payload_arguments,
        }) = types.get(ty)
        else {
            return false;
        };
        if self.typed.copyability(ty) != Copyability::Copyable {
            return false;
        }
        let Some(projection) = self.typed.aggregate_projection(operand) else {
            return false;
        };
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return false;
        };
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.concrete(projection.ty()) != Some(ty)
            || receiver.source_unit() != operand.source_unit()
        {
            return false;
        }
        let Some(UnitTypeKind::EnumCase { root, .. }) = self
            .typed
            .expression_type(receiver)
            .and_then(|ty| types.get(ty))
        else {
            return false;
        };
        let Some(root) = self.concrete(*root) else {
            return false;
        };
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = types.get(root)
        else {
            return false;
        };
        self.typed.copyability(root) == Copyability::Copyable
            && (Some(*declaration) == self.names.builtin_result_declaration()
                || (arguments.is_empty()
                    && payload_arguments.is_empty()
                    && self
                        .typed
                        .signatures()
                        .declaration(*payload)
                        .and_then(|signature| signature.nominal())
                        .is_some_and(|nominal| nominal.kind() == NominalKind::ValueClass)))
    }

    pub(super) fn builtin_display(
        &self,
        target: lang_frontend::type_checking::UnitDisplayTarget,
        ty: UnitTypeId,
    ) -> Option<BuiltinType> {
        let UnitTypeKind::Builtin(builtin) = self.typed.types().get(ty)? else {
            return None;
        };
        match target {
            lang_frontend::type_checking::UnitDisplayTarget::Builtin(expected)
                if expected != *builtin =>
            {
                None
            }
            _ => Some(*builtin),
        }
    }
}
