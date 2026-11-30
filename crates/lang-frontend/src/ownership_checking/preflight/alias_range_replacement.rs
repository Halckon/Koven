//! Confirm selected alias overwrites against the final Unit's ordinary facts.
use super::*;

pub(super) fn certify(owned: &CompilationUnitOwnership) -> HashMap<UnitSymbolId, UnitExpressionId> {
    let results = owned.borrow_results();
    let candidates = &results.alias_range_replacements;
    if candidates.is_empty() {
        return HashMap::new();
    }
    let mut claims = HashMap::new();
    let mut roots = HashSet::new();
    for candidate in candidates {
        for binding in candidate.bindings {
            insert_unique(&mut claims, binding, candidate.control);
        }
        roots.extend([candidate.spare, candidate.backing]);
    }
    let mut ends = HashMap::new();
    let mut bindings = HashMap::new();
    let mut source_keys = HashSet::new();
    for (ordinal, end) in results.ends().iter().enumerate() {
        if claims.contains_key(&end.binding()) {
            insert_unique(&mut ends, end.binding(), (end.point(), ordinal));
        }
    }
    for binding in results.bindings() {
        if claims.contains_key(&binding.binding()) {
            insert_unique(&mut bindings, binding.binding(), binding);
            if let Some(source) = binding.source_loan() {
                source_keys.insert((source.call(), source.argument()));
            }
        }
    }
    let mut loans = HashMap::new();
    for loan in owned.loans() {
        let key = (loan.call(), loan.argument());
        if source_keys.contains(&key) {
            insert_unique(&mut loans, key, loan);
        }
    }
    let mut drops = HashMap::new();
    let mut drop_counts = HashMap::<_, usize>::new();
    for drop in owned.drops() {
        if let UnitDropTarget::Named(root) = drop.target()
            && roots.contains(&root)
        {
            *drop_counts.entry(root).or_default() += 1;
            insert_unique(&mut drops, (root, drop.point()), drop);
        }
    }
    let mut moves = HashMap::new();
    for delivery in owned.value_deliveries() {
        if delivery.kind() == UnitValueDeliveryKind::Move
            && let Some(place) = delivery.place()
            && roots.contains(&place.root())
        {
            insert_unique(&mut moves, place.root(), delivery);
        }
    }
    let admitted = |candidate: &crate::ownership_checking::borrow_result::AliasRangeReplacement<
        UnitExpressionId,
        UnitSymbolId,
        UnitDropPoint,
    >|
     -> Option<()> {
        let [parent, child] = candidate.bindings;
        let source = candidate.control.source_unit();
        if [parent, child, candidate.spare, candidate.backing]
            .iter()
            .any(|binding| binding.source_unit() != source)
            || candidate.spare_decl.source_unit() != source
            || candidate.rhs.iter().any(|rhs| rhs.source_unit() != source)
            || candidate.rhs[0] == candidate.rhs[1]
            || !matches!(candidate.end, UnitDropPoint::AfterStatement(stmt) if stmt.source_unit() == source)
            || candidate
                .bindings
                .iter()
                .any(|binding| claims.get(binding).copied().flatten() != Some(candidate.control))
        {
            return None;
        }
        let (parent_end, parent_order) = (*ends.get(&parent)?)?;
        let (child_end, child_order) = (*ends.get(&child)?)?;
        if parent_end != candidate.end || child_end != candidate.end || child_order >= parent_order
        {
            return None;
        }
        let parent = (*bindings.get(&parent)?)?;
        let child = (*bindings.get(&child)?)?;
        if parent.storage() != BorrowBindingStorage::NewRangeDescriptor
            || child.storage() != BorrowBindingStorage::BorrowedCarrierMetadata
            || child.parent() != Some(parent.binding())
            || child.source_loan().is_some()
            || child.origin() != parent.origin()
            || !matches!(parent.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == candidate.backing)
        {
            return None;
        }
        let loan = parent.source_loan()?;
        let retained = (*loans.get(&(loan.call(), loan.argument()))?)?;
        if parent.initializer() != loan.call()
            || loan.call().source_unit() != source
            || loan.argument().source_unit() != source
            || retained.kind() != LoanKind::Shared
            || retained.target() != parent.origin()
            || drop_counts.get(&candidate.spare) != Some(&1)
            || drop_counts.contains_key(&candidate.backing)
        {
            return None;
        }
        // Both assignments reinitialize the slot. The unused previous
        // generation must have been dropped once at its original declaration.
        let old = (*drops.get(&(
            candidate.spare,
            UnitDropPoint::AfterStatement(candidate.spare_decl),
        ))?)?;
        if old.is_conditional_temporary()
            || old.value_origin() != candidate.spare_origin
            || candidate
                .rhs
                .into_iter()
                .any(|rhs| owned.call_may_dispatch(rhs) != Some(true))
        {
            return None;
        }
        for (root, (call, operand)) in [candidate.backing, candidate.spare]
            .into_iter()
            .zip(candidate.moves)
        {
            let moved = (*moves.get(&root)?)?;
            if call.source_unit() != source
                || operand.source_unit() != source
                || moved.call() != call
                || moved.argument() != operand
                || !moved.place().is_some_and(|place| place.is_root())
            {
                return None;
            }
        }
        Some(())
    };
    candidates
        .iter()
        .filter(|candidate| admitted(candidate).is_some())
        .flat_map(|candidate| {
            candidate
                .bindings
                .map(|binding| (binding, candidate.control))
        })
        .collect()
}

// A proves an unused declaration-time retirement; B is sealed by the Planner
// on real normal edges. Neither can substitute for the other's obligations.
pub(super) fn controls(
    owned: &CompilationUnitOwnership,
) -> HashMap<UnitSymbolId, UnitExpressionId> {
    let mut result = certify(owned);
    let lexical = &owned.borrow_results().lexical_alias_replacements;
    if lexical.is_empty() || !owned.diagnostics().is_empty() || !owned.deferred().is_empty() {
        return result;
    }
    let mut claims = HashMap::new();
    let mut operands = HashSet::new();
    for proof in lexical {
        for binding in proof.bindings {
            insert_unique(&mut claims, binding, proof.control);
        }
        operands.insert(proof.operand);
    }
    let mut moves = HashMap::new();
    for delivery in owned.value_deliveries() {
        if operands.contains(&delivery.argument()) {
            insert_unique(&mut moves, delivery.argument(), delivery);
        }
    }
    for proof in lexical {
        let source = proof.control.source_unit();
        let Some(Some(moved)) = moves.get(&proof.operand) else {
            continue;
        };
        if proof.call.source_unit() != source
            || proof.operand.source_unit() != source
            || proof.backing.source_unit() != source
            || proof.bindings.iter().any(|binding| {
                binding.source_unit() != source
                    || claims.get(binding).copied().flatten() != Some(proof.control)
                    || result.contains_key(binding)
            })
            || moved.call() != proof.call
            || moved.kind() != UnitValueDeliveryKind::Move
            || !moved
                .place()
                .is_some_and(|place| place.is_root() && place.root() == proof.backing)
        {
            continue;
        }
        result.extend(proof.bindings.map(|binding| (binding, proof.control)));
    }
    result
}
