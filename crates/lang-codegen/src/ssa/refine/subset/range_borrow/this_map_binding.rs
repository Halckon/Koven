//! Narrow lexical `borrow val` of an immutable Map field on the current shared receiver.
//! The frontend deliberately represents a direct this-field lease as a field-root place.
//! Reuse that exact checked loan and the existing field/result cleanup; do not invent a new path.

use super::*;
use crate::ssa::refine::drop_index::BindingFact;
use lang_frontend::{
    ownership_checking::LoanKind,
    parser::{Item, NameMarker, StringPart, VariableKind},
    type_checking::{UnitAggregateProjectionKind, UnitAggregateProjectionReceiver},
};

impl Checker<'_, '_> {
    pub(super) fn current_receiver_map_result_binding(
        &mut self,
        fact: &BindingFact,
        initializer: ExpressionId,
        source: BorrowSourceLoan<UnitExpressionId>,
    ) -> bool {
        let id = self.id(initializer);
        let Some(map) = self
            .inputs
            .drop_index
            .and_then(|index| index.r06_map_require_value(self.inputs.typed, id))
            .copied()
        else {
            return false;
        };
        // A storage walk is needed only after the singleton class/field
        // and exact Map loan seal succeeds. Rejected unrelated classes never
        // recurse through all of their fields at this new fallback.
        let accepted = self
            .prove_current_receiver_map_binding(fact, map, source)
            .is_some()
            && self.stable_index_field_type(map.receiver().expression())
                == self.expression_type_of(map.receiver())
            && self.map_query_key(map.key().expression(), self.c(map.key_type()));
        #[cfg(test)]
        crate::ssa::refine::route_gate_trace::map_boundary::record(
            self.inputs.parsed.source_id(),
            id,
            "subset-direct-this-map-binding",
            Some(accepted),
        );
        accepted
    }

    fn prove_current_receiver_map_binding(
        &self,
        fact: &BindingFact,
        map: UnitMapRequireValueDescriptor,
        source: BorrowSourceLoan<UnitExpressionId>,
    ) -> Option<()> {
        let inputs = self.inputs;
        let current = inputs.receiver?;
        let owner = inputs.function_owner?;
        let item = inputs.function_item?;
        let unit = inputs.source_unit;
        let file = inputs.parsed.source_id();
        let string = inputs.typed.types().builtin(BuiltinType::String)?;
        let call = map.expression();
        let operand = map.receiver();
        let key = map.key();
        if current.owner != owner
            || current.mode != ParameterMode::Borrow
            || !self.unit(inputs.return_type)
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.static_self.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.direct_capture_worker.is_some()
            || self.loops != 0
            || self.in_runtime_if_arm
            || fact.is_cursor()
            || fact.storage() != BorrowBindingStorage::BorrowedStorage
            || fact.parent().is_some()
            || fact.initializer() != call
            || fact.binding().source_unit() != unit
            || fact.marker_span().source_id() != file
            || fact.source_loan() != Some(source)
            || source.call() != call
            || source.argument() != operand
            || [call, operand, key]
                .iter()
                .any(|id| id.source_unit() != unit)
            || map.key_type() != string
            || map.value_type() != string
            || inputs.typed.expression_type(call) != Some(string)
        {
            return None;
        }
        let map_ty = inputs.typed.expression_type(operand)?;
        if !matches!(inputs.typed.types().get(map_ty),
            Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::MutableMap, arguments })
                if arguments.as_slice() == [string, string])
        {
            return None;
        }
        let names = inputs.names.names();
        let registered = names.index().source_units().get(unit.index())?;
        let declaration = names.index().declarations().get(owner.index())?;
        let source_names = names.source_units().get(unit.index())?;
        if registered.id() != unit
            || registered.source_id() != file
            || source_names.source_unit() != unit
            || source_names.resolution().source_id() != file
            || declaration.id() != owner
            || declaration.source_unit() != unit
            || declaration.name_span().source_id() != file
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let scope = ast.items().get(item).ok()?.span();
        let classifier = ast.items().get(declaration.root()).ok()?;
        let Item::Classifier(class) = classifier.payload() else {
            return None;
        };
        let expressions = ast.expressions();
        let call_node = expressions.get(call.expression()).ok()?;
        let receiver_node = expressions.get(operand.expression()).ok()?;
        let key_node = expressions.get(key.expression()).ok()?;
        let Expression::Member {
            receiver,
            name_span,
            safe: false,
            ..
        } = receiver_node.payload()
        else {
            return None;
        };
        let this_id = self.id(*receiver);
        let this_node = expressions.get(*receiver).ok()?;
        if !matches!(call_node.payload(), Expression::Call { .. })
            || !matches!(this_node.payload(), Expression::This)
            || self.reference(*receiver).is_some()
            || !matches!(key_node.payload(), Expression::String { parts }
                if parts.iter().all(|p| matches!(p, StringPart::Text(_))))
            || inputs.typed.expression_type(this_id) != Some(current.ty)
            || inputs.typed.expression_type(key) != Some(string)
            || classifier.span().source_id() != file
            || scope.source_id() != file
            || classifier.span().start() > scope.start()
            || classifier.span().end() < scope.end()
            || [
                call_node.span(),
                receiver_node.span(),
                this_node.span(),
                key_node.span(),
                fact.marker_span(),
            ]
            .iter()
            .any(|span| {
                span.source_id() != file || span.start() < scope.start() || span.end() > scope.end()
            })
        {
            return None;
        }
        let index = inputs.drop_index?;
        let projection = index.r06_projection(inputs.typed, operand)?;
        let this_matches = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(declaration) => declaration == owner,
            UnitAggregateProjectionReceiver::Expression(actual) => actual == this_id,
        };
        let field = projection.field();
        if !this_matches
            || projection.expression() != operand
            || projection.kind() != UnitAggregateProjectionKind::Field
            || projection.ty() != map_ty
            || field.source_unit() != unit
            || !matches!(fact.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == field)
        {
            return None;
        }
        let field_symbol = source_names
            .resolution()
            .symbols()
            .get(field.symbol().index())?;
        let constructor = class.primary_constructor.as_ref()?;
        let [actual] = constructor.fields.as_slice() else {
            return None;
        };
        let (nominal, arguments) = self.class_signature(current.ty)?;
        let [signature] = nominal.fields() else {
            return None;
        };
        if field_symbol.id() != field.symbol()
            || field_symbol.span().source_id() != file
            || field_symbol.kind() != lang_frontend::name_resolution::SymbolKind::Field
            || actual.kind != VariableKind::Val
            || actual.name != NameMarker::Present(field_symbol.span())
            || nominal.declaration() != owner
            || !arguments.is_empty()
            || signature.symbol() != field
            || signature.ty() != map_ty
            || inputs.sources.slice(*name_span).ok()? != signature.name()
        {
            return None;
        }
        let rows = inputs.owned.loans();
        let receiver_loan = index.exact_call_loan(call, operand, rows)?;
        let key_loan = index.exact_call_loan(call, key, rows)?;
        (index.call_loan_count(call, rows) == 2
            && receiver_loan.kind() == LoanKind::Shared
            && receiver_loan.target() == fact.origin()
            && receiver_loan.begin_span() == receiver_node.span()
            && receiver_loan.end_span() == call_node.span()
            && key_loan.kind() == LoanKind::Shared
            && key_loan.target() == &UnitLoanTarget::Temporary(key)
            && key_loan.begin_span() == key_node.span()
            && key_loan.end_span() == call_node.span()
            && inputs.typed.expression_falls_through(call) == Some(true)
            && inputs.typed.expression_falls_through(operand) == Some(true)
            && inputs.typed.expression_falls_through(key) == Some(true))
        .then_some(())
    }
}
