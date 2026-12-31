//! Private feature-only Codegen consumption of the actual sealed BR-X04 FE handoff.
//! No ordinary indexed-place admission; no pointer dereference or receipt escape.
use std::cell::RefCell;

use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{Brx04PrivateProjection, UnitDropFact, UnitLoweringFacts},
    parser::Expression,
    source::SourceId,
    type_checking::{
        CompilationUnitTypes, SequentialContainerKind, UnitAggregateProjectionDescriptor,
        UnitAggregateProjectionReceiver, UnitElementPlaceDescriptor, UnitExpressionId, UnitItemId,
        ValidatedCompilationUnitTypes,
    },
};

use super::{RefineInputs, drop_index::BindingFact};

#[derive(Clone, Copy)]
struct Receipt {
    typed: *const CompilationUnitTypes,
    binding: *const BindingFact,
    owner_drop: *const UnitDropFact,
    source: SourceId,
    function: UnitItemId,
    owner: UnitSymbolId,
    binding_symbol: UnitSymbolId,
    address: UnitElementPlaceDescriptor,
    fields: [UnitAggregateProjectionDescriptor; 2],
}
thread_local! {static ACTIVE: RefCell<Option<Receipt>> = const { RefCell::new(None) };}

/// Arm only while borrowing the unconstructible actual FE proof and its actual
/// facts. Identity pointers are compared, never dereferenced. The frontend's
/// higher-ranked outer callback and this reset keep the receipt scoped.
pub(in crate::ssa) fn with<R>(
    proof: &Brx04PrivateProjection<'_>,
    facts: &dyn UnitLoweringFacts,
    typed: &ValidatedCompilationUnitTypes,
    run: impl FnOnce() -> R,
) -> Option<R> {
    let [binding] = facts.borrow_results().bindings() else {
        return None;
    };
    if !std::ptr::eq(binding, proof.binding_fact())
        || !facts
            .drops()
            .iter()
            .any(|row| std::ptr::eq(row, proof.owner_drop()))
        || !facts.is_compatible_with(typed)
    {
        return None;
    }
    let receipt = Receipt {
        typed: typed.types(),
        binding,
        owner_drop: proof.owner_drop(),
        source: proof.source(),
        function: proof.function(),
        owner: proof.owner(),
        binding_symbol: proof.binding(),
        address: proof.address(),
        fields: *proof.fields(),
    };
    let armed = ACTIVE.with(|active| {
        let mut active = active.borrow_mut();
        if active.is_some() {
            return false;
        }
        *active = Some(receipt);
        true
    });
    if !armed {
        return None;
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.with(|active| {
                active.borrow_mut().take();
            });
        }
    }
    let _reset = Reset;
    Some(run())
}

fn active(inputs: &RefineInputs<'_>) -> Option<Receipt> {
    let receipt = ACTIVE.with(|slot| *slot.borrow())?;
    let [binding] = inputs.owned.borrow_results().bindings() else {
        return None;
    };
    if !std::ptr::eq(inputs.typed, receipt.typed)
        || !std::ptr::eq(binding, receipt.binding)
        || !inputs
            .owned
            .drops()
            .iter()
            .any(|row| std::ptr::eq(row, receipt.owner_drop))
        || inputs.parsed.source_id() != receipt.source
        || inputs.span.source_id() != receipt.source
        || inputs.source_unit != receipt.function.source_unit()
        || inputs.function_item != Some(receipt.function.item())
        || inputs.receiver.is_some()
        || !inputs.parameters.is_empty()
        || !inputs.substitutions.is_empty()
        || inputs.static_self.is_some()
        || inputs.constant_owned.is_some()
    {
        return None;
    }
    let [middle, leaf] = receipt.fields;
    let address = receipt.address;
    if binding.binding() != receipt.binding_symbol
        || binding.initializer() != leaf.expression()
        || address.container() != SequentialContainerKind::List
        || inputs.typed.element_place(address.expression()) != Some(address)
        || inputs.typed.aggregate_projection(middle.expression()) != Some(middle)
        || inputs.typed.aggregate_projection(leaf.expression()) != Some(leaf)
        || middle.receiver() != UnitAggregateProjectionReceiver::Expression(address.expression())
        || leaf.receiver() != UnitAggregateProjectionReceiver::Expression(middle.expression())
    {
        return None;
    }
    let ast = inputs.parsed.ast().expressions();
    let node = ast.get(address.expression().expression()).ok()?;
    let Expression::Index { receiver, index } = node.payload() else {
        return None;
    };
    let receiver_node = ast.get(*receiver).ok()?;
    if address.receiver() != UnitExpressionId::new(inputs.source_unit, *receiver)
        || address.index() != UnitExpressionId::new(inputs.source_unit, *index)
        || !matches!(receiver_node.payload(), Expression::Name)
        || inputs
            .references
            .get(&(receiver_node.span().start(), receiver_node.span().end()))
            != Some(&receipt.owner)
    {
        return None;
    }
    Some(receipt)
}

pub(super) fn initializer(inputs: &RefineInputs<'_>, id: UnitExpressionId) -> Option<UnitSymbolId> {
    let receipt = active(inputs)?;
    (receipt.fields[1].expression() == id).then_some(receipt.owner)
}
pub(super) fn index_owner(inputs: &RefineInputs<'_>, id: UnitExpressionId) -> Option<UnitSymbolId> {
    let receipt = active(inputs)?;
    (receipt.address.expression() == id).then_some(receipt.owner)
}
pub(super) fn field_origin(inputs: &RefineInputs<'_>, id: UnitExpressionId) -> bool {
    active(inputs)
        .is_some_and(|receipt| receipt.fields.iter().any(|field| field.expression() == id))
}
