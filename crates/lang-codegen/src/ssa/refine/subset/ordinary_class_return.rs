//! Refine trigger for a checked return of a scalar field of a local class.
use lang_frontend::parser::Expression;

use super::{Checker, ExpressionId};

impl Checker<'_, '_> {
    /// An existing ordinary field read followed by retirement of its local class
    /// owner is a Refine trigger only on a reached conditional arm. Straight
    /// returns keep their existing route. The common body, drop, and SSA checks
    /// still govern every path; this does not manufacture or move a drop.
    pub(super) fn return_retires_closed_class(
        &self,
        returned: ExpressionId,
        value: ExpressionId,
    ) -> bool {
        use lang_frontend::{
            ownership_checking::{UnitDropPoint, UnitDropTarget},
            type_checking::{UnitAggregateProjectionKind, UnitAggregateProjectionReceiver},
        };

        let inputs = self.inputs;
        if self.migrated
            || !self.in_runtime_if_arm
            || inputs.function_item.is_none()
            || !self.scalar(inputs.return_type)
        {
            return false;
        }
        let value = self.id(self.ungrouped(value));
        let Some(field) = inputs.typed.aggregate_projection(value) else {
            return false;
        };
        let UnitAggregateProjectionReceiver::Expression(receiver) = field.receiver() else {
            return false;
        };
        if field.kind() != UnitAggregateProjectionKind::Field
            || receiver.source_unit() != inputs.source_unit
            || self.c(field.ty()) != inputs.return_type
            || inputs.typed.non_null_use(receiver).is_some()
        {
            return false;
        }
        let name = self.ungrouped(receiver.expression());
        if !inputs
            .parsed
            .ast()
            .expressions()
            .get(name)
            .is_ok_and(|node| matches!(node.payload(), Expression::Name))
        {
            return false;
        }
        let Some(owner) = self.reference(name) else {
            return false;
        };
        // Formation identifies a local, not its liveness. The exact named
        // retirement below independently proves the selected path cleans it up.
        if self.parameter_mode(owner).is_some()
            || !self.known.contains(&owner)
            || inputs
                .owned
                .formed_owned_locals()
                .binary_search(&owner)
                .is_err()
            || !self.symbol_type(owner).is_some_and(|ty| {
                self.closed_nonresource_class(ty)
                    && self.expression_type_of(receiver) == Some(ty)
                    && self.class_field(ty, field.field())
            })
        {
            return false;
        }
        let points = [
            UnitDropPoint::AfterExpression(value),
            UnitDropPoint::ControlTransfer(self.id(returned)),
        ];
        let facts = inputs.owned.drops();
        let for_owner = |fact: &lang_frontend::ownership_checking::UnitDropFact| {
            !fact.is_conditional_temporary() && fact.target() == UnitDropTarget::Named(owner)
        };
        let matching = if let Some(index) = inputs.drop_index {
            points
                .into_iter()
                .flat_map(|point| index.emission_rows(point, facts))
                .filter_map(|&row| facts.get(row))
                .filter(|fact| points.contains(&fact.point()) && for_owner(fact))
                .take(2)
                .count()
        } else {
            facts
                .iter()
                .filter(|fact| points.contains(&fact.point()) && for_owner(fact))
                .take(2)
                .count()
        };
        matching == 1
    }
}
