//! SPEC-1366: a direct Copy Long field from an ordinary temporary class can
//! feed builtin display. Its real FE cleanup belongs to that display call.
use super::*;
use lang_frontend::type_checking::{
    UnitAggregateProjectionKind, UnitAggregateProjectionReceiver, UnitConstructionTarget,
};

impl Checker<'_, '_> {
    /// Invoked only after the ordinary builtin-display descriptor selected Long.
    /// No ambient "current call" state and no change to general field admission.
    pub(super) fn constructor_long_display(
        &mut self,
        call: ExpressionId,
        operand: ExpressionId,
    ) -> Option<bool> {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let call_id = self.id(call);
        let operand_id = self.id(operand);
        let nodes = inputs.parsed.ast().expressions();
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = *nodes.get(operand).ok()?.payload()
        else {
            return None;
        };
        let constructor = receiver;
        let parent = self.id(constructor);
        let parent_node = nodes.get(constructor).ok()?;
        let Expression::Call { arguments, .. } = parent_node.payload() else {
            return None;
        };
        let index = inputs.drop_index?;
        let projection = index.r06_projection(typed, operand_id)?;
        let descriptor = index.r05_construction(typed, parent)?;
        let owner = self.expression_type(constructor)?;
        let ty = self.expression_type(operand)?;
        let (nominal, type_arguments) = self.class_signature(owner)?;
        let [field] = nominal.fields() else {
            return None;
        };
        let [argument] = descriptor.arguments() else {
            return None;
        };
        let [authored] = arguments.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty()
            || !nominal.type_parameters().is_empty()
            || nominal.symbol().source_unit() != inputs.source_unit
            || descriptor.target() != UnitConstructionTarget::Nominal(nominal.declaration())
            || !descriptor.instance().type_arguments().is_empty()
            || self.c(descriptor.result_type()) != owner
            || projection.kind() != UnitAggregateProjectionKind::Field
            || projection.receiver() != UnitAggregateProjectionReceiver::Expression(parent)
            || projection.field() != field.symbol()
            || self.c(projection.ty()) != ty
            || self.c(field.ty()) != ty
            || self.kind(ty) != Some(&UnitTypeKind::Builtin(BuiltinType::Long))
            || !self.storage_type(ty)
            || self.copyability_of(ty) != Copyability::Copyable
            || !self.unspecialized(operand)
            || !self.class_field(owner, projection.field())
            || authored.named_prefix.is_some()
            || authored.mode_marker.is_some()
            || argument.argument() != self.id(authored.value)
            || argument.parameter_symbol() != Some(field.symbol())
            || argument.parameter_index() != 0
            || argument.evaluation_index() != 0
            || self.c(argument.parameter_type()) != ty
            || typed.expression_category(parent) != Some(ExpressionCategory::Temporary)
            || typed.expression_category(operand_id) != Some(ExpressionCategory::Place)
            || [parent, operand_id, call_id]
                .into_iter()
                .any(|id| typed.expression_falls_through(id) != Some(true))
        {
            return None;
        }
        if !index.exact_display_parent_drop(
            inputs.owned.drops(),
            parent,
            call_id,
            parent_node.span(),
        ) {
            // A contradictory row at the *selected* display point is a real
            // refusal, not permission to retry with the legacy early cleanup.
            let facts = inputs.owned.drops();
            if index
                .factory_temporary_rows(parent, facts)
                .iter()
                .any(|ordinal| {
                    facts.get(*ordinal).is_some_and(|row| {
                        row.point()
                            == lang_frontend::ownership_checking::UnitDropPoint::CallReturn(call_id)
                    })
                })
            {
                return Some(false);
            }
            // Preserve preexisting ordinary AfterExpression cases.
            return None;
        }
        // The original class construction proof checks the real root obligation,
        // all delivery identities and argument evaluation. It may update state,
        // so a rejected candidate must not retry the original path.
        let accepted = self.expression(constructor);
        self.migrated |= accepted;
        Some(accepted)
    }
}
