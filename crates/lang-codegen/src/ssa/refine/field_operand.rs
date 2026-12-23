//! Source-qualified shared field operands for Refine operations.

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitIterationOwnershipPlan, UnitIterationSourceAccess,
        UnitLoanTarget, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
    },
    parser::Expression,
    type_checking::{
        BuiltinType, Copyability, NominalKind, ParameterMode, UnitAggregateProjectionDescriptor,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitCallReceiverOrigin,
        UnitExpressionId, UnitTypeKind,
    },
};

use super::RefineInputs;

impl RefineInputs<'_> {
    /// An evaluated String fragment borrowing one field from a class place.
    /// Temporary/nullable receivers, arbitrary projection chains, and Inout are
    /// not covered by this specific interpolation admission.
    pub(super) fn interpolated_class_string_field(&self, operand: UnitExpressionId) -> bool {
        self.interpolated_class_string_field_inner(operand)
            .is_some()
    }

    fn interpolated_class_string_field_inner(&self, operand: UnitExpressionId) -> Option<()> {
        if operand.source_unit() != self.source_unit
            || self.owned.interpolation_operand_completes(operand) != Some(true)
        {
            return None;
        }
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let arg = UnitExpressionId::new(self.source_unit, ungroup(operand.expression())?);
        let projection = self.typed.aggregate_projection(arg)?;
        let ty = self.concrete(projection.ty())?;
        if projection.expression() != arg
            || projection.kind() != UnitAggregateProjectionKind::Field
            || self.concrete(self.typed.expression_type(arg)?) != Some(ty)
            || self.typed.types().get(ty) != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        {
            return None;
        }
        let parent = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(declaration) => {
                self.receiver
                    .filter(|receiver| {
                        receiver.owner == declaration && receiver.mode == ParameterMode::Borrow
                    })?
                    .ty
            }
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.source_unit {
                    return None;
                }
                let root = ungroup(receiver.expression())?;
                let root_id = UnitExpressionId::new(self.source_unit, root);
                if self.typed.non_null_use(receiver).is_some()
                    || self.typed.non_null_use(root_id).is_some()
                {
                    return None;
                }
                let ty = self.concrete(self.typed.expression_type(receiver)?)?;
                let node = self.parsed.ast().expressions().get(root).ok()?;
                match node.payload() {
                    Expression::This => {
                        self.receiver.filter(|receiver| {
                            receiver.mode == ParameterMode::Borrow && receiver.ty == ty
                        })?;
                    }
                    Expression::Name => {
                        let span = node.span();
                        let symbol = *self.references.get(&(span.start(), span.end()))?;
                        if self.concrete(self.typed.symbol_type(symbol)?) != Some(ty)
                            || !(self.owned.binding_kind(symbol)
                                == Some(OwnershipBindingKind::Shared)
                                || self
                                    .owned
                                    .formed_owned_locals()
                                    .binary_search(&symbol)
                                    .is_ok())
                        {
                            return None;
                        }
                    }
                    _ => return None,
                }
                ty
            }
        };
        let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(parent)? else {
            return None;
        };
        let class = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        (matches!(class.kind(), NominalKind::Class | NominalKind::ValueClass)
            && class
                .fields()
                .iter()
                .any(|field| field.symbol() == projection.field()))
        .then_some(())
    }

    /// A completed built-in String interpolation reads the selected field of a
    /// named, formed MoveOnly enum local without taking the case payload.
    pub(super) fn interpolated_owned_enum_string_payload(
        &self,
        operand: UnitExpressionId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        if operand.source_unit() != self.source_unit
            || self.owned.interpolation_operand_completes(operand) != Some(true)
        {
            return None;
        }
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let arg = UnitExpressionId::new(self.source_unit, ungroup(operand.expression())?);
        let projection = self.typed.aggregate_projection(arg)?;
        let ty = self.concrete(projection.ty())?;
        if projection.expression() != arg
            || projection.kind() != UnitAggregateProjectionKind::Field
            || self.concrete(self.typed.expression_type(arg)?) != Some(ty)
            || self.typed.types().get(ty) != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        {
            return None;
        }
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if receiver.source_unit() != self.source_unit {
            return None;
        }
        let UnitTypeKind::EnumCase { root, case } = self
            .typed
            .types()
            .get(self.typed.expression_type(receiver)?)?
        else {
            return None;
        };
        let carrier = self.concrete(*root)?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.typed.types().get(carrier)?
        else {
            return None;
        };
        if !arguments.is_empty() || self.typed.copyability(carrier) != Copyability::MoveOnly {
            return None;
        }
        let nominal = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        if nominal.kind() != NominalKind::EnumClass
            || !nominal.enum_cases().iter().any(|variant| {
                variant.type_symbol() == *case
                    && variant.payloads().iter().any(|field| {
                        field.symbol() == projection.field()
                            && self.concrete(field.ty()) == Some(ty)
                    })
            })
        {
            return None;
        }
        let root = ungroup(receiver.expression())?;
        let root_id = UnitExpressionId::new(self.source_unit, root);
        if self.typed.non_null_use(receiver).is_some() || self.typed.non_null_use(root_id).is_some()
        {
            return None;
        }
        let node = self.parsed.ast().expressions().get(root).ok()?;
        let span = node.span();
        let symbol = *self.references.get(&(span.start(), span.end()))?;
        (matches!(node.payload(), Expression::Name)
            && self.concrete(self.typed.symbol_type(symbol)?) == Some(carrier)
            && self
                .owned
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_ok())
        .then_some(projection)
    }

    /// Matches a sequential provider against a single field of a named, owned Result.Ok.
    pub(super) fn result_success_iteration_field(
        &self,
        plan: &UnitIterationOwnershipPlan,
        source: ExpressionId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        if plan.source_access() != UnitIterationSourceAccess::Owned
            || plan.descriptor().source() != UnitExpressionId::new(self.source_unit, source)
        {
            return None;
        }
        let UnitLoanTarget::Place(place) = plan.source()? else {
            return None;
        };
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let field = self
            .typed
            .aggregate_projection(UnitExpressionId::new(self.source_unit, ungroup(source)?))?;
        let UnitAggregateProjectionReceiver::Expression(parent) = field.receiver() else {
            return None;
        };
        let field_type = self.concrete(field.ty())?;
        if field.kind() != UnitAggregateProjectionKind::Field
            || parent.source_unit() != self.source_unit
            || Some(field_type) != self.concrete(plan.descriptor().source_type())
            || place.as_field_path() != Some(&[field.field()])
        {
            return None;
        }
        let types = self.typed.types();
        let UnitTypeKind::EnumCase { root, case } =
            types.get(self.typed.expression_type(parent)?)?
        else {
            return None;
        };
        let UnitTypeKind::Nominal { declaration, .. } = types.get(self.concrete(*root)?)? else {
            return None;
        };
        if Some(*declaration) != self.names.builtin_result_declaration() {
            return None;
        }
        let ok = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .enum_cases()
            .iter()
            .find(|variant| variant.type_symbol() == *case && variant.name() == "Ok")?;
        let [payload] = ok.payloads() else {
            return None;
        };
        let owner = self
            .parsed
            .ast()
            .expressions()
            .get(ungroup(parent.expression())?)
            .ok()?;
        let span = owner.span();
        (payload.symbol() == field.field()
            && matches!(owner.payload(), Expression::Name)
            && self.references.get(&(span.start(), span.end())) == Some(&place.root()))
        .then_some(field)
    }

    pub(super) fn is_field_projection(&self, expression: ExpressionId) -> bool {
        let Ok(root) =
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span)
        else {
            return false;
        };
        self.typed
            .aggregate_projection(UnitExpressionId::new(self.source_unit, root))
            .is_some_and(|projection| projection.kind() == UnitAggregateProjectionKind::Field)
    }

    pub(super) fn has_shared_field_operand_loan(
        &self,
        consumer: ExpressionId,
        operand: ExpressionId,
    ) -> bool {
        matches!(
            self.shared_field_operand_target(consumer, operand),
            Some(UnitLoanTarget::Place(_))
        )
    }

    // Retain the first exact shared operand fact. A later Place row must not
    // obscure a different first target when projection/materialization consume it.
    pub(super) fn shared_field_operand_target(
        &self,
        consumer: ExpressionId,
        operand: ExpressionId,
    ) -> Option<&UnitLoanTarget> {
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        if !self.is_field_projection(operand) {
            return None;
        }
        self.owned
            .loans()
            .iter()
            .find(|loan| {
                loan.call() == id(consumer)
                    && loan.argument() == id(operand)
                    && loan.kind() == LoanKind::Shared
            })
            .map(|loan| loan.target())
    }

    /// getOrNull publishes a receiver fact instead of an argument loan.
    pub(super) fn get_or_null_field_receiver(
        &self,
        consumer: ExpressionId,
        operand: ExpressionId,
    ) -> bool {
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        let Some(descriptor) = self.typed.container_get_or_null(id(consumer)) else {
            return false;
        };
        let receiver = id(operand);
        if descriptor.receiver() != receiver {
            return false;
        }
        let Ok(root) = crate::ssa::borrow_result_support::ungroup(self.parsed, operand, self.span)
        else {
            return false;
        };
        let Some(field) = self.typed.aggregate_projection(id(root)) else {
            return false;
        };
        field.kind() == UnitAggregateProjectionKind::Field
            && self.owned.receiver_fact(id(consumer)).is_some_and(|fact| {
                fact.source() == UnitCallReceiverOrigin::Expression(receiver)
                    && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
                    && fact.receiver_type() == descriptor.container_type()
                    && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                        if place.fields().last() == Some(&field.field()) && place.elements().is_empty())
            })
    }
}
