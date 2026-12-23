//! Shared receiver lookup for bounded routes, with single-call binding, end and drop indices.
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        LoanKind, UnitConditionalReceiverDeliveryFact, UnitDropPoint, UnitDropTarget, UnitLoanFact,
        UnitLoweringFacts, UnitOwnershipBindingDescriptor, UnitReceiverCallPrefixEndFact,
        UnitReceiverCallReturnEndFact, UnitReceiverOwnershipFact, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    type_checking::{UnitCallReceiverOrigin, UnitExpressionId},
};
use std::{
    cell::OnceCell,
    collections::{HashMap, HashSet},
};

type SharedCallOperands = HashSet<(UnitExpressionId, UnitExpressionId)>;

#[derive(Default)]
struct ScalarReturnReceiverRows {
    receiver: HashMap<UnitExpressionId, Option<usize>>,
    prefix: HashMap<UnitExpressionId, Option<usize>>,
    normal: HashMap<UnitExpressionId, Option<usize>>,
}

fn unique_rows<K: Eq + std::hash::Hash>(
    keys: impl Iterator<Item = K>,
) -> HashMap<K, Option<usize>> {
    let mut index = HashMap::new();
    for (ordinal, key) in keys.enumerate() {
        index
            .entry(key)
            .and_modify(|prior| *prior = None)
            .or_insert(Some(ordinal));
    }
    index
}

#[derive(Default)]
struct NormalMemberTransports {
    calls: HashMap<UnitExpressionId, Option<usize>>,
    entry_roots: HashSet<UnitSymbolId>,
    entry_calls: HashSet<UnitExpressionId>,
}

#[derive(Default)]
pub(in crate::ssa) struct SingleReceiverFacts {
    normal_member_transports: OnceCell<NormalMemberTransports>,
    scalar_returns: OnceCell<ScalarReturnReceiverRows>,
    propagation_ends: OnceCell<HashMap<(UnitExpressionId, UnitDropPoint), Option<usize>>>,
    temporary_receivers: OnceCell<HashMap<Option<UnitExpressionId>, Option<usize>>>,
    bindings: OnceCell<HashMap<UnitSymbolId, usize>>,
    receivers: OnceCell<HashMap<UnitExpressionId, usize>>,
    conditional_deliveries: OnceCell<HashMap<UnitExpressionId, usize>>,
    ends: OnceCell<HashMap<UnitExpressionId, Vec<usize>>>,
    shared_call_operands: OnceCell<SharedCallOperands>,
    named_drops: OnceCell<HashSet<(UnitExpressionId, UnitSymbolId)>>,
}

impl SingleReceiverFacts {
    pub(super) fn normal_member_transport<'a>(
        &self,
        owned: &'a dyn UnitLoweringFacts,
        call: UnitExpressionId,
    ) -> Option<&'a lang_frontend::ownership_checking::UnitBorrowCallTransportFact> {
        let rows = owned.normal_member_borrow_transports();
        if rows.is_empty() {
            return None;
        }
        let index = self.normal_member_index(owned);
        rows.get((*index.calls.get(&call)?)?)
    }

    fn normal_member_index(&self, owned: &dyn UnitLoweringFacts) -> &NormalMemberTransports {
        self.normal_member_transports.get_or_init(|| {
            let mut index = NormalMemberTransports::default();
            for (ordinal, row) in owned.normal_member_borrow_transports().iter().enumerate() {
                if let Some(receiver) = row.member_receiver() {
                    index
                        .calls
                        .entry(receiver.call())
                        .and_modify(|prior| *prior = None)
                        .or_insert(Some(ordinal));
                    if let Some(lang_frontend::ownership_checking::UnitLoanTarget::Place(place)) =
                        row.member_scalar().map(|scalar| scalar.target())
                    {
                        index.entry_roots.insert(place.root());
                        index.entry_calls.insert(receiver.call());
                    }
                }
            }
            index
        })
    }

    pub(super) fn has_entry_scalar_call(
        &self,
        owned: &dyn UnitLoweringFacts,
        call: UnitExpressionId,
    ) -> bool {
        !owned.normal_member_borrow_transports().is_empty()
            && self.normal_member_index(owned).entry_calls.contains(&call)
    }

    pub(in crate::ssa) fn requires_member_entry_scalar(
        &self,
        owned: &dyn UnitLoweringFacts,
        parameters: &[UnitSymbolId],
    ) -> bool {
        !owned.normal_member_borrow_transports().is_empty()
            && parameters
                .iter()
                .any(|p| self.normal_member_index(owned).entry_roots.contains(p))
    }

    pub(super) fn scalar_return_receiver<'a>(
        &self,
        owned: &'a dyn UnitLoweringFacts,
        call: UnitExpressionId,
        returned: UnitExpressionId,
    ) -> Option<&'a UnitReceiverOwnershipFact> {
        let early = owned.receiver_call_prefix_ends();
        if early.is_empty() {
            return None;
        }
        let normal = owned.receiver_call_return_ends();
        let receivers = owned.receiver_facts();
        let index = self
            .scalar_returns
            .get_or_init(|| ScalarReturnReceiverRows {
                receiver: unique_rows(receivers.iter().map(UnitReceiverOwnershipFact::call)),
                prefix: unique_rows(early.iter().map(|row| row.receiver().call())),
                normal: unique_rows(normal.iter().map(|row| row.receiver().call())),
            });
        let receiver = receivers.get((*index.receiver.get(&call)?)?)?;
        let early = early.get((*index.prefix.get(&call)?)?)?;
        let normal = normal.get((*index.normal.get(&call)?)?)?;
        (receiver == early.receiver()
            && receiver == normal.receiver()
            && early.point() == UnitDropPoint::ControlTransfer(returned)
            && normal.point() == UnitDropPoint::CallReturn(call)
            && early.preceding_drops() == 0
            && early.preceding_call_loan_ends() == 0
            && early.preceding_receiver_loan_ends() == 0)
            .then_some(receiver)
    }

    pub(super) fn propagation_ends_argument(
        &self,
        owned: &dyn UnitLoweringFacts,
        transfer: UnitExpressionId,
        loan: &UnitLoanFact,
    ) -> bool {
        self.propagation_end(owned, transfer, loan.call())
            .is_some_and(|end| end.propagation_arguments().contains(loan))
    }

    /// A nested receiver is lent before the enclosing argument has produced its value.
    /// Use the receiver's own identity, independent of the outer operand's span.
    pub(super) fn propagating_temporary_receiver<'a>(
        &self,
        owned: &'a dyn UnitLoweringFacts,
        transfer: UnitExpressionId,
        owner: UnitExpressionId,
    ) -> Option<&'a UnitReceiverOwnershipFact> {
        let receivers = owned.receiver_facts();
        let index = self.temporary_receivers.get_or_init(|| {
            unique_rows(receivers.iter().map(|receiver| match receiver.target() {
                UnitReceiverOwnershipTarget::Temporary(origin) => Some(*origin),
                _ => None,
            }))
        });
        let receiver = receivers.get((*index.get(&Some(owner))?)?)?;
        (receiver.kind() == UnitReceiverOwnershipKind::SharedLoan
            && receiver.source() == UnitCallReceiverOrigin::Expression(owner)
            && self
                .propagation_end(owned, transfer, receiver.call())?
                .receiver()
                == receiver)
            .then_some(receiver)
    }

    /// Match the same receiver on the normal path and this particular `?` exit.
    fn propagation_end<'a>(
        &self,
        owned: &'a dyn UnitLoweringFacts,
        transfer: UnitExpressionId,
        call: UnitExpressionId,
    ) -> Option<&'a UnitReceiverCallPrefixEndFact> {
        let ends = owned.receiver_call_prefix_ends();
        let exit = UnitDropPoint::ControlTransfer(transfer);
        let index = self.propagation_ends.get_or_init(|| {
            unique_rows(ends.iter().map(|end| (end.receiver().call(), end.point())))
        });
        let end = ends.get((*index.get(&(call, exit))?)?)?;
        let receiver = self.receiver(owned, call)?;
        let normal_ok = match end.receiver().kind() {
            UnitReceiverOwnershipKind::SharedLoan => self
                .unique_call_return_end(owned, call)
                .is_some_and(|ret| ret.receiver() == end.receiver()),
            UnitReceiverOwnershipKind::ExclusiveLoan => {
                end.receiver().is_receiver_reservation()
                    && end.receiver().activation_point() == Some(call)
            }
            _ => false,
        };
        (end.point() == exit
            && end.preceding_drops() == 0
            && receiver == end.receiver()
            && normal_ok)
            .then_some(end)
    }

    pub(super) fn binding<'a>(
        &self,
        owned: &'a dyn UnitLoweringFacts,
        symbol: UnitSymbolId,
    ) -> Option<&'a UnitOwnershipBindingDescriptor> {
        let index = self.bindings.get_or_init(|| {
            first_slots(owned.bindings().iter().map(|binding| {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| c.route_bindings += 1);
                binding.symbol()
            }))
        });
        let matched = index
            .get(&symbol)
            .and_then(|&slot| owned.bindings().get(slot))?;
        (matched.symbol() == symbol).then_some(matched)
    }

    pub(super) fn receiver<'a>(
        &self,
        owned: &'a dyn UnitLoweringFacts,
        call: UnitExpressionId,
    ) -> Option<&'a UnitReceiverOwnershipFact> {
        let index = self.receivers.get_or_init(|| {
            first_slots(owned.receiver_facts().iter().map(|fact| {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| c.receiver_rows += 1);
                fact.call()
            }))
        });
        #[cfg(test)]
        super::receiver_receipt::work_count::visit(|c| c.receiver_probes += 1);
        let fact = index
            .get(&call)
            .and_then(|&slot| owned.receiver_facts().get(slot))?;
        (fact.call() == call).then_some(fact)
    }

    pub(super) fn conditional_delivery(
        &self,
        owned: &dyn UnitLoweringFacts,
        call: UnitExpressionId,
    ) -> Option<UnitConditionalReceiverDeliveryFact> {
        let facts = owned.conditional_receiver_deliveries();
        if facts.is_empty() {
            return None;
        }
        let index = self.conditional_deliveries.get_or_init(|| {
            first_slots(facts.iter().map(|fact| {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| c.conditional_receiver_rows += 1);
                fact.call()
            }))
        });
        #[cfg(test)]
        super::receiver_receipt::work_count::visit(|c| c.conditional_receiver_probes += 1);
        let fact = *index.get(&call).and_then(|&slot| facts.get(slot))?;
        if fact.call() != call {
            return None;
        }
        #[cfg(test)]
        super::receiver_receipt::work_count::visit(|c| c.conditional_receiver_hits += 1);
        Some(fact)
    }

    /// Existence, not the first receiver row: preserve every shared operand witness.
    pub(super) fn has_shared_call_operand(
        &self,
        owned: &dyn UnitLoweringFacts,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        ungrouped: UnitExpressionId,
    ) -> bool {
        let index = self.shared_call_operands.get_or_init(|| {
            let mut keys = HashSet::new();
            for loan in owned.loans() {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| c.shared_operand_rows += 1);
                if loan.kind() == LoanKind::Shared {
                    keys.insert((loan.call(), loan.argument()));
                }
            }
            for fact in owned.receiver_facts() {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| c.shared_operand_rows += 1);
                if fact.kind() == UnitReceiverOwnershipKind::SharedLoan
                    && let UnitCallReceiverOrigin::Expression(argument) = fact.source()
                {
                    keys.insert((fact.call(), argument));
                }
            }
            keys
        });
        #[cfg(test)]
        super::receiver_receipt::work_count::visit(|c| c.shared_operand_queries += 1);
        index.contains(&(call, argument))
            || (ungrouped != argument && index.contains(&(call, ungrouped)))
    }

    pub(super) fn has_end(
        &self,
        owned: &dyn UnitLoweringFacts,
        call: UnitExpressionId,
        mut matches: impl FnMut(&UnitReceiverCallReturnEndFact) -> bool,
    ) -> bool {
        let index = self.return_end_index(owned);
        index.get(&call).into_iter().flatten().any(|&slot| {
            owned
                .receiver_call_return_ends()
                .get(slot)
                .is_some_and(|end| end.point() == UnitDropPoint::CallReturn(call) && matches(end))
        })
    }

    pub(super) fn unique_call_return_end<'a>(
        &self,
        owned: &'a dyn UnitLoweringFacts,
        call: UnitExpressionId,
    ) -> Option<&'a UnitReceiverCallReturnEndFact> {
        let [slot] = self.return_end_index(owned).get(&call)?.as_slice() else {
            return None;
        };
        owned.receiver_call_return_ends().get(*slot)
    }

    fn return_end_index(
        &self,
        owned: &dyn UnitLoweringFacts,
    ) -> &HashMap<UnitExpressionId, Vec<usize>> {
        self.ends.get_or_init(|| {
            let mut index = HashMap::<_, Vec<_>>::new();
            for (slot, end) in owned.receiver_call_return_ends().iter().enumerate() {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| c.route_ends += 1);
                if let UnitDropPoint::CallReturn(id) = end.point() {
                    index.entry(id).or_default().push(slot);
                }
            }
            index
        })
    }

    pub(super) fn has_named_drop(
        &self,
        owned: &dyn UnitLoweringFacts,
        call: UnitExpressionId,
        symbol: UnitSymbolId,
    ) -> bool {
        let index = self.named_drops.get_or_init(|| {
            let mut index = HashSet::new();
            for drop in owned.drops() {
                #[cfg(test)]
                super::receiver_receipt::work_count::visit(|c| c.route_drops += 1);
                if let (UnitDropPoint::CallReturn(call), UnitDropTarget::Named(symbol)) =
                    (drop.point(), drop.target())
                {
                    // This gate asks only for existence; receipt validation still uses all slots.
                    index.insert((call, symbol));
                }
            }
            index
        });
        index.contains(&(call, symbol))
    }
}

// Use the first row as the linear query does; duplicates cannot replace that row.
fn first_slots<K: Eq + std::hash::Hash>(keys: impl Iterator<Item = K>) -> HashMap<K, usize> {
    let mut index = HashMap::new();
    for (slot, key) in keys.enumerate() {
        index.entry(key).or_insert(slot);
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssa::unit_lower_test_support;
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };

    #[test]
    fn single_receiver_facts_preserve_first_match_and_reject_wrong_source_and_slots() {
        let mut sources = SourceMap::new();
        let (main, parsed) = unit_lower_test_support::parsed(
            &mut sources,
            "main.ko",
            "class Node() { fun touch(): Int = 1 }\nfun a(own node: Node): Unit { node.touch() }\nfun b(own node: Node): Unit { node.touch() }",
        );
        let (aux, helper) =
            unit_lower_test_support::parsed(&mut sources, "aux.ko", "fun other(): Int = 0");
        let inputs = [
            SourceUnitInput::new("root", "main.ko", main, &parsed),
            SourceUnitInput::new("root", "aux.ko", aux, &helper),
        ];
        let (environment, types) = standard_environments();
        let (names, _, owned) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let owned = owned.ownership();
        let [wanted, other] = owned.receiver_call_return_ends() else {
            panic!("two actual ends");
        };
        let call = wanted.receiver().call();
        let wrong_source = UnitExpressionId::new(
            names
                .names()
                .index()
                .source_units()
                .iter()
                .find(|source| source.source_id() == aux)
                .unwrap()
                .id(),
            call.expression(),
        );
        let UnitReceiverOwnershipTarget::Place(place) = wanted.receiver().target() else {
            panic!("root");
        };
        let UnitReceiverOwnershipTarget::Place(other_place) = other.receiver().target() else {
            panic!("second root");
        };
        let root = place.root();
        assert_ne!(wrong_source, call);
        assert_eq!(wrong_source.expression(), call.expression());
        assert_eq!(
            first_slots([root, other_place.root(), root].into_iter())[&root],
            0,
        );

        let index = SingleReceiverFacts::default();
        assert_eq!(index.binding(owned, root).unwrap().symbol(), root);
        assert!(index.has_end(owned, call, |end| end == wanted));
        assert!(!index.has_end(owned, call, |end| end == other));
        assert!(!index.has_end(owned, wrong_source, |_| true));
        assert!(index.has_named_drop(owned, call, root));
        assert!(!index.has_named_drop(owned, wrong_source, root));
        assert!(!index.has_named_drop(owned, call, other_place.root()));

        // Mutate only the private copied lookup, not the actual front-end records.
        let mut index = index;
        assert_eq!(index.receiver(owned, call), owned.receiver_fact(call));
        assert!(index.receiver(owned, wrong_source).is_none());
        let other_call = other.receiver().call();
        assert_eq!(first_slots([call, other_call, call].into_iter())[&call], 0);
        let wrong_slot = owned
            .receiver_facts()
            .iter()
            .position(|f| f.call() == other_call)
            .unwrap();
        let receivers = index.receivers.get_mut().unwrap();
        receivers.insert(call, wrong_slot);
        assert!(index.receiver(owned, call).is_none());

        let slot = owned
            .bindings()
            .iter()
            .position(|binding| binding.symbol() == other_place.root())
            .unwrap();
        index.bindings.get_mut().unwrap().insert(root, slot);
        assert!(index.binding(owned, root).is_none());
        let slots = index.ends.get_mut().unwrap().get_mut(&call).unwrap();
        *slots = vec![usize::MAX, 1, 0, 0];
        let mut compared = 0;
        assert!(index.has_end(owned, call, |end| {
            compared += 1;
            end == wanted
        }));
        assert_eq!(compared, 1);
        assert!(!index.has_end(owned, call, |end| end == other));
    }
}
