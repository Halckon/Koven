//! Call-specific read-only key lane; no change to general map_query_key
//! or the deliberately separate Map field receiver admission.
use super::*;
use lang_frontend::type_checking::{UnitAggregateProjectionReceiver, UnitTypeKind};

impl Checker<'_, '_> {
    pub(super) fn independent_owned_string_map_key(
        &self,
        map: UnitMapRequireValueDescriptor,
    ) -> bool {
        self.checked_independent_owned_string_map_key(map).is_some()
    }

    fn checked_independent_owned_string_map_key(
        &self,
        map: UnitMapRequireValueDescriptor,
    ) -> Option<()> {
        let inputs = self.inputs;
        let source = inputs.parsed.source_id();
        if inputs.function_item.is_none()
            || inputs.function_owner.is_some()
            || inputs.receiver.is_some()
            || !inputs.substitutions.is_empty()
            || self.loops != 0
            || self.in_runtime_if_arm
            || !self.string(self.c(map.key_type()))
        {
            return None;
        }
        let key = map.key();
        let receiver = map.receiver();
        let call = map.expression();
        let unit = inputs.source_unit;
        if [key, receiver, call]
            .iter()
            .any(|id| id.source_unit() != unit)
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let call_node = ast.expressions().get(call.expression()).ok()?;
        if !matches!(call_node.payload(), Expression::Call { .. })
            || call_node.span().source_id() != source
        {
            return None;
        }
        let key_node = ast.expressions().get(key.expression()).ok()?;
        let Expression::Member {
            receiver: parent,
            safe: false,
            ..
        } = key_node.payload()
        else {
            return None;
        };
        let parent_node = ast.expressions().get(*parent).ok()?;
        let map_node = ast.expressions().get(receiver.expression()).ok()?;
        if !matches!(parent_node.payload(), Expression::Name)
            || !matches!(map_node.payload(), Expression::Name)
            || [key_node.span(), parent_node.span(), map_node.span()]
                .iter()
                .any(|span| span.source_id() != source)
        {
            return None;
        }
        let owner = self.reference(*parent)?;
        let map_ty = self.expression_type_of(receiver)?;
        let map_owner = self.named_map_owner(receiver.expression(), map_ty, false)?;
        let owned = inputs.owned.formed_owned_locals();
        if owner == map_owner
            || !self.known.contains(&owner)
            || self.parameter_mode(owner).is_some()
            || self.parameter_mode(map_owner).is_some()
            || owned.binary_search(&owner).is_err()
            || owned.binary_search(&map_owner).is_err()
        {
            return None;
        }
        let index = inputs.drop_index?;
        let projection = index.r06_projection(inputs.typed, key)?;
        let owner_ty = self.expression_type(*parent)?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.kind(owner_ty)?
        else {
            return None;
        };
        if !arguments.is_empty()
            || !self.class(owner_ty)
            || !index.direct_map_key_nonnullable_owner(
                inputs.typed,
                owner,
                self.id(*parent),
                key,
                owner_ty,
            )
            || projection.receiver()
                != UnitAggregateProjectionReceiver::Expression(self.id(*parent))
            || self.c(projection.ty()) != self.c(map.key_type())
            || self.expression_type_of(key) != Some(self.c(map.key_type()))
            || !self.unspecialized(key.expression())
            || !index.direct_map_key_source(
                inputs.parsed,
                inputs.names,
                unit,
                owner,
                *declaration,
                projection.field(),
            )
        {
            return None;
        }
        // Intrinsic requireValue owns the result loan on the Map, not the key.
        // The two checked operands must be distinct exact shared loan rows.
        if !index.direct_map_key_loan_rows(
            call,
            receiver,
            key,
            (map_owner, owner, projection.field()),
            inputs.owned.loans(),
        ) || !inputs.has_shared_field_argument(call, key, owner, projection.field())
        {
            return None;
        }
        let rows = inputs.owned.loans();
        for (operand, span) in [(receiver, map_node.span()), (key, key_node.span())] {
            let loan = index.exact_call_loan(call, operand, rows)?;
            if loan.begin_span() != span || loan.end_span() != call_node.span() {
                return None;
            }
        }
        Some(())
    }
}
