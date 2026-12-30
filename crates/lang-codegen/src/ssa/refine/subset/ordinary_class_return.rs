//! Refine trigger for a checked return of a scalar field of a local class.
use lang_frontend::parser::Expression;

use super::{Checker, ExpressionId, RefineBody, source_function_identity::source_function_item};
use lang_frontend::{
    name_resolution::{ScopeKind, SymbolKind},
    parser::LiteralKind,
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, UnitCallableTarget,
        UnitConstructionDescriptor,
    },
};

impl Checker<'_, '_> {
    /// Nominate an already checked, directly returned heap construction.
    /// This free-function Long factory is the producer of the existing
    /// temporary-parent Display lane; no caller fact or new lowering is needed.
    /// Call only after construction has checked its complete root and deliveries.
    pub(super) fn direct_plain_long_factory_construction(
        &self,
        expression: ExpressionId,
        descriptor: &UnitConstructionDescriptor,
    ) -> bool {
        self.checked_plain_long_factory_construction(expression, descriptor)
            .is_some()
    }

    fn checked_plain_long_factory_construction(
        &self,
        expression: ExpressionId,
        descriptor: &UnitConstructionDescriptor,
    ) -> Option<()> {
        let inputs = self.inputs;
        let id = self.id(expression);
        let ty = self.c(descriptor.result_type());
        let long = inputs.typed.types().builtin(BuiltinType::Long)?;
        if inputs.receiver.is_some()
            || inputs.function_owner.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.parameters.is_empty()
            || !inputs.modes.is_empty()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || !matches!(inputs.body, RefineBody::Expression(root) if root == expression)
            || ty != inputs.return_type
            || !self.closed_nonresource_class(ty)
            || self.copyability_of(ty) != Copyability::MoveOnly
            || !matches!(self.class_fields(ty).as_deref(), Some([field]) if *field == long)
        {
            return None;
        }
        let (nominal, args) = self.class_signature(ty)?;
        let [field] = nominal.fields() else {
            return None;
        };
        let [argument] = descriptor.arguments() else {
            return None;
        };
        let value = argument.argument();
        if !args.is_empty()
            || !nominal.type_parameters().is_empty()
            || nominal.symbol().source_unit() != inputs.source_unit
            || !descriptor.instance().type_arguments().is_empty()
            || descriptor.expression() != id
            || argument.parameter_symbol() != Some(field.symbol())
            || argument.parameter_type() != long
            || field.ty() != long
            || value.source_unit() != inputs.source_unit
            || self.expression_type(value.expression()) != Some(long)
            || !matches!(
                inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(value.expression())
                    .ok()?
                    .payload(),
                Expression::Literal(LiteralKind::Integer(_))
            )
            || inputs.typed.expression_falls_through(value) != Some(true)
            || inputs.typed.expression_falls_through(id) != Some(true)
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return None;
        };
        let names = inputs.names.names();
        let record = names.index().declarations().get(declaration.index())?;
        let registered = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        let source = names.source_units().get(inputs.source_unit.index())?;
        let symbol = names.declaration_symbol(declaration)?;
        let authored = source.resolution().symbols().get(symbol.symbol().index())?;
        let scope = source.resolution().scopes().get(authored.scope().index())?;
        let signature = inputs
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let item = inputs.function_item?;
        if key.is_specialized()
            || key.deinit_owner().is_some()
            || record.id() != declaration
            || record.kind() != SymbolKind::Function
            || record.source_unit() != inputs.source_unit
            || registered.id() != inputs.source_unit
            || registered.source_id() != inputs.parsed.source_id()
            || source.source_unit() != inputs.source_unit
            || source.resolution().source_id() != registered.source_id()
            || symbol.source_unit() != inputs.source_unit
            || authored.id() != symbol.symbol()
            || authored.is_synthetic()
            || authored.kind() != SymbolKind::Function
            || authored.span() != record.name_span()
            || scope.id() != authored.scope()
            || scope.kind() != ScopeKind::File
            || scope.parent().is_some()
            || source_function_item(
                inputs.parsed,
                record.root(),
                record.name_span(),
                item,
                &inputs.body,
            )?
            || signature.target() != UnitCallableTarget::Declaration(declaration)
            || signature.name_span() != record.name_span()
            || !signature.has_body()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || !signature.type_parameters().is_empty()
            || !signature.parameters().is_empty()
            || signature.return_type() != ty
            || signature.result_source() != CallableResultSource::Owned
        {
            return None;
        }
        // The checked result is delivered as the function's owner, not
        // destroyed locally. Ordinary drop validation still governs the body.
        let span = inputs.scope_span()?;
        let index = inputs.drop_index?;
        (index
            .candidates(inputs.names, inputs.source_unit, span, inputs.owned.drops())?
            .is_empty()
            && index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    span,
                    inputs.owned.conditional_receiver_drops(),
                )?
                .is_empty())
        .then_some(())
    }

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
