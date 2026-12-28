//! Compound-assignment subset admission rules (`+=`, `-=`, `*=`, `/=`, `%=`).
use super::*;

impl Checker<'_, '_> {
    pub(super) fn numeric_type(&self, ty: UnitTypeId) -> bool {
        self.integer_type(ty)
            || matches!(
                self.kind(ty),
                Some(UnitTypeKind::Builtin(kind))
                    if crate::ssa::lowering_support::is_float_builtin(*kind)
            )
    }

    pub(super) fn compound_rhs_matches(&self, value: ExpressionId, target_ty: UnitTypeId) -> bool {
        self.expression_type(value).is_some_and(|ty| {
            ty == target_ty
                || matches!(
                    self.kind(ty),
                    Some(UnitTypeKind::Builtin(BuiltinType::Nothing))
                )
        })
    }

    pub(super) fn compound_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
    ) -> bool {
        let Ok(target_node) = self.inputs.parsed.ast().expressions().get(target) else {
            return false;
        };
        if !matches!(target_node.payload(), Expression::Name) {
            return false;
        }
        let Some(symbol) = self.reference(target) else {
            return false;
        };
        let Some(target_ty) = self.expression_type(target) else {
            return false;
        };
        let floating = matches!(
            self.kind(target_ty),
            Some(UnitTypeKind::Builtin(kind))
                if crate::ssa::lowering_support::is_float_builtin(*kind)
        );
        let mode = self.parameter_mode(symbol);
        let inout = mode == Some(ParameterMode::Inout);
        if !self.known.contains(&symbol)
            || self.callables.contains(&symbol)
            || self.for_borrowed.contains(&symbol)
            || !matches!(mode, None | Some(ParameterMode::Inout))
            || self.symbol_type(symbol) != Some(target_ty)
            || !self.numeric_type(target_ty)
            || !self.compound_rhs_matches(value, target_ty)
        {
            return false;
        }
        if (floating || inout)
            && !self
                .inputs
                .typed
                .assignment(self.id(assignment))
                .is_some_and(|descriptor| {
                    descriptor.target() == self.id(target)
                        && descriptor.value() == self.id(value)
                        && descriptor.operator() == operator
                        && self.c(descriptor.target_type()) == target_ty
                })
        {
            return false;
        }
        let ok = self.expression(value);
        self.migrated |= ok && (floating || inout);
        self.view_symbols.remove(&symbol);
        ok
    }

    pub(super) fn field_compound_assignment(
        &mut self,
        assignment: ExpressionId,
        target: ExpressionId,
        operator: AssignmentOperator,
        value: ExpressionId,
    ) -> bool {
        if let Some(path) = self.inputs.element_field_path(target) {
            return self.element_field_assignment(assignment, target, operator, value, &path);
        }
        use super::receiver::Owner;
        use lang_frontend::type_checking::{
            UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        };

        let typed = self.inputs.typed;
        let (assignment_id, target_id) = (self.id(assignment), self.id(target));
        let inner_target = self.ungrouped(target);
        let (Some(descriptor), Some(projection)) = (
            typed.assignment(assignment_id),
            typed.aggregate_projection(self.id(inner_target)),
        ) else {
            return false;
        };
        let field_type = self.c(projection.ty());
        if descriptor.target() != target_id
            || descriptor.value() != self.id(value)
            || descriptor.operator() != operator
            || self.c(descriptor.target_type()) != field_type
            || projection.kind() != UnitAggregateProjectionKind::Field
            || !self.numeric_type(field_type)
            || !self.compound_rhs_matches(value, field_type)
        {
            return false;
        }
        let owner = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return false;
                }
                Owner::Expression(receiver.expression())
            }
            UnitAggregateProjectionReceiver::This(declaration) => Owner::This(declaration),
        };
        let owner_ok = self
            .nested_receiver_owner(projection.receiver())
            .or_else(|| self.owner_type(owner, ParameterMode::Inout))
            .is_some_and(|owner| {
                self.class_field(owner, projection.field())
                    || ((self.value_class(owner) || self.move_value_class(owner))
                        && self.value_signature(owner).is_some_and(|(nominal, args)| {
                            args.is_empty()
                                && nominal
                                    .fields()
                                    .iter()
                                    .any(|field| field.symbol() == projection.field())
                        }))
            });
        if !owner_ok || !self.expression(value) {
            return false;
        }
        self.migrated = true;
        self.replacements.insert(assignment_id);
        true
    }
}
