//! SPEC-1366: a direct Long display of an ordinary owned factory result.
//! The pre-existing typed/source plan and actual parent cleanup authorize
//! the existing field read and display emission; no new owner or loan.
use super::*;
use lang_frontend::{
    name_resolution::{ScopeKind, SymbolKind},
    type_checking::{
        ParameterMode, UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitCallReceiverOrigin,
    },
};

impl Checker<'_, '_> {
    pub(super) fn factory_long_display(
        &mut self,
        call: ExpressionId,
        operand: ExpressionId,
    ) -> Option<bool> {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let call_id = self.id(call);
        let operand_id = self.id(operand);
        let nodes = inputs.parsed.ast().expressions();
        let operand_node = nodes.get(operand).ok()?;
        let call_node = nodes.get(call).ok()?;
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = *operand_node.payload()
        else {
            return None;
        };
        let parent = self.id(receiver);
        let parent_node = nodes.get(receiver).ok()?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = parent_node.payload()
        else {
            return None;
        };
        let index = inputs.drop_index?;
        let projection = index.r06_projection(typed, operand_id)?;
        let descriptor = typed.call(parent)?;
        let owner = self.expression_type(receiver)?;
        let ty = self.expression_type(operand)?;
        let (nominal, type_args) = self.class_signature(owner)?;
        let [field] = nominal.fields() else {
            return None;
        };
        if !arguments.is_empty()
            || !type_arguments.is_empty()
            || !descriptor.arguments().is_empty()
            || !type_args.is_empty()
            || !nominal.type_parameters().is_empty()
            || nominal.symbol().source_unit() != inputs.source_unit
            || typed.is_resource_type(owner) != Some(false)
            || self.copyability_of(owner) != Copyability::MoveOnly
            || projection.expression() != operand_id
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
            || typed.expression_category(parent) != Some(ExpressionCategory::Temporary)
            || typed.expression_category(operand_id) != Some(ExpressionCategory::Place)
            || [parent, operand_id, call_id]
                .into_iter()
                .any(|id| typed.expression_falls_through(id) != Some(true))
        {
            return None;
        }
        let facts = inputs.owned.drops();
        // Once this exact shape selects the display boundary, contradictory
        // cleanup or missing source/dispatch evidence cannot retry with the
        // legacy early-cleanup admission. Only absence is legacy.
        if !index.selected_display_parent_drop(facts, parent, call_id, parent_node.span())? {
            return Some(false);
        }
        // The shared direct-call proof checks the declaration reference,
        // unspecialized plan dispatch, signature, source and completion.
        if (|| {
            let target = self.driver_direct_target(parent, *callee, &[], &[], owner)?;
            let names = inputs.names.names();
            let declaration = names.index().declarations().get(target.index())?;
            let symbol = names.declaration_symbol(target)?;
            let resolution = names
                .source_units()
                .get(inputs.source_unit.index())?
                .resolution();
            let record = resolution.symbols().get(symbol.symbol().index())?;
            let scope = resolution.scopes().get(record.scope().index())?;
            (symbol.source_unit() == inputs.source_unit
                && record.id() == symbol.symbol()
                && record.kind() == SymbolKind::Function
                && !record.is_synthetic()
                && record.span() == declaration.name_span()
                && scope.kind() == ScopeKind::File
                && scope.parent().is_none()
                && Some(declaration.root()) != inputs.function_item)
                .then_some(())
        })()
        .is_none()
        {
            return Some(false);
        }
        // The typed Display has no explicit arguments. Ordinary FE publishes
        // its shared temporary projection as a receiver fact, not UnitLoanFact;
        // the actual parent cleanup and physical short field borrow stay separate.
        let display_receiver = typed
            .call(call_id)
            .filter(|display| {
                display.expression() == call_id
                    && display.is_display_requirement()
                    && display.arguments().is_empty()
            })
            .and_then(|display| display.receiver());
        if !display_receiver.is_some_and(|receiver| {
            receiver.origin() == UnitCallReceiverOrigin::Expression(operand_id)
                && receiver.mode() == ParameterMode::Borrow
                && receiver.category() == ExpressionCategory::Place
                && receiver.ty() == ty
        }) || index.call_loan_count(call_id, inputs.owned.loans()) != 0
            || !index.exact_display_parent_receiver(
                inputs.owned.receiver_facts(),
                call_id,
                operand_id,
                parent,
                ty,
                (operand_node.span(), call_node.span()),
            )
        {
            return Some(false);
        }
        let accepted = self.expression(receiver);
        self.migrated |= accepted;
        Some(accepted)
    }
}
