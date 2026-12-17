//! Unlike a consuming call, a payload take splits its arm at a tag recheck.
//! The active edge, not the original arm block, must feed the nullable join.
use super::*;
use crate::ssa::refine::body::{RAbort, RefinedBody};
use lang_frontend::ownership_checking::PreparedWhenResource;

impl Builder<'_, '_> {
    /// Preserve the original type-test split. As with when, a tag recheck
    /// moves the real take to a distinct block; never guess its predecessor.
    pub(in crate::ssa::refine::build) fn join_result_if(
        &mut self,
        control: lang_frontend::type_checking::UnitExpressionId,
        [yes, no]: [BlockRef; 2],
        exits: &[BlockRef],
        join: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        use lang_frontend::parser::Expression;
        let Some((proof, nullable)) = self
            .inputs
            .when_resource
            .filter(|(row, _)| row.control() == control)
        else {
            return Ok(());
        };
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let [consumed, retained] = exits else {
            return Err(invalid());
        };
        let (Expression::If { condition, .. }, _) = self.node(control.expression())? else {
            return Err(invalid());
        };
        let (
            Expression::TypeTest {
                type_ref,
                negated: false,
                ..
            },
            _,
        ) = self.node(condition)?
        else {
            return Err(invalid());
        };
        if proof.result_test() != Some(self.unit(condition))
            || self.inputs.partial_resource.is_some()
        {
            return Err(invalid());
        }
        let owner = *self.bindings.get(&proof.root()).ok_or_else(invalid)?;
        let variant = self.type_test_variant(proof.resource(), type_ref, span)?;
        self.join_when_resource(
            (proof, nullable),
            (owner, variant),
            [Some((yes, *consumed)), Some((no, *retained))],
            join,
            span,
        )
    }

    pub(in crate::ssa::refine::build) fn join_when_resource(
        &mut self,
        (proof, nullable): (&PreparedWhenResource, SsaTypeId),
        (owner, variant): (Slot, usize),
        arms: [Option<(BlockRef, BlockRef)>; 2],
        join: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let (take, consumed) = arms
            .get(proof.consumed_entry())
            .copied()
            .flatten()
            .ok_or_else(invalid)?;
        let (keep, retained) = arms
            .get(proof.retained_entry())
            .copied()
            .flatten()
            .ok_or_else(invalid)?;
        let ordinary = match proof.ordered_preceding().next() {
            Some(prior) => {
                let UnitDropTarget::Named(symbol) = prior.target() else {
                    return Err(invalid());
                };
                if symbol == proof.root() || prior.point() != proof.exit() {
                    return Err(invalid());
                }
                Some((symbol, prior.value_origin()))
            }
            None => None,
        };
        if !matches!(proof.exit(), UnitDropPoint::AfterStatement(_))
            || self.partial_resource_carrier.is_some()
            || self.partial_resource_consumed
            || self.current(span)? != join
            || self.bindings.get(&proof.root()) != Some(&owner)
            || self.body.slots.get(owner.0)
                != Some(&EntityType::Value(self.ssa_type(proof.resource(), span)?))
            || keep != retained
            || take == consumed
            || take == retained
            || (proof.ordered_preceding().nth(1).is_some()
                && proof.ordered_preceding().any(|fact| {
                    !matches!(fact.target(), UnitDropTarget::Named(symbol)
                    if self.bindings.get(&symbol).is_some_and(|&slot| slot != owner))
                }))
        {
            return Err(invalid());
        }
        let take_span = self.span(proof.payload().expression());
        let Some((
            RTerm::Branch {
                when_true,
                when_false,
                ..
            },
            test_span,
        )) = &self.body.blocks.get(take.0).ok_or_else(invalid)?.terminator
        else {
            return Err(invalid());
        };
        if *test_span != take_span
            || !match proof.bound_test() {
                None => *when_true == consumed,
                Some(test) => {
                    test.source_unit() == proof.control().source_unit()
                        && bound_result_edges(
                            &self.body,
                            [*when_true, consumed],
                            [take, *when_false, retained, join],
                            self.span(test.expression()),
                            owner,
                        )
                }
            }
            || !matches!(self.body.blocks.get(when_false.0).and_then(|b| b.terminator.as_ref()),
                Some((RTerm::Abort(RAbort::UnmatchedWhen), site)) if *site == take_span)
        {
            return Err(invalid());
        }
        let active = self.body.blocks.get(when_true.0).ok_or_else(invalid)?;
        if !active.statements.first().is_some_and(|stmt| stmt.span == take_span &&
            matches!(stmt.op, ROp::TaggedTake { owner: actual, variant: tag } if actual == owner && tag == variant))
            || self.body.blocks.get(retained.0).ok_or_else(invalid)?.statements.iter()
                .any(|stmt| matches!(stmt.op, ROp::TaggedTake {owner: actual, ..} | ROp::Drop {owner: actual} if actual == owner))
        {
            return Err(invalid());
        }
        let slot = OwnerPredecessors { consumed, retained }.materialize(
            &mut self.body,
            self.types.ssa_types,
            owner,
            nullable,
            join,
            span,
        )?;
        self.partial_resource_carrier = Some(PartialResourceCarrier {
            slot,
            first_drop: None,
            point: proof.exit(),
            ordinary,
        });
        Ok(())
    }

    /// All ordinary values already have a binding. No new owner, storage,
    /// branch or manual ordinary Drop is introduced by a longer exit.
    pub(super) fn finish_when_prior_drops(
        &mut self,
        carrier: PartialResourceCarrier,
        proof: &PreparedWhenResource,
        facts: &[(usize, UnitDropTarget, Span)],
        span: Span,
    ) -> Result<(), LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let anchor = proof.ordered_preceding().next().ok_or_else(invalid)?;
        if carrier.first_drop.is_some()
            || carrier.point != anchor.point()
            || !matches!(anchor.target(), UnitDropTarget::Named(symbol)
                if carrier.ordinary == Some((symbol, anchor.value_origin())))
            || !facts
                .iter()
                .map(|&(_, target, origin)| (target, origin))
                .eq(proof
                    .ordered_preceding()
                    .map(|fact| (fact.target(), fact.value_origin())))
        {
            return Err(invalid());
        }
        let mut expected = Vec::with_capacity(facts.len());
        for fact in proof.ordered_preceding() {
            let UnitDropTarget::Named(symbol) = fact.target() else {
                return Err(invalid());
            };
            if symbol == proof.root()
                || fact.point() != carrier.point
                || fact.is_conditional_temporary()
            {
                return Err(invalid());
            }
            let slot = *self.bindings.get(&symbol).ok_or_else(invalid)?;
            expected.push((slot, fact.value_origin()));
        }
        if !distinct_prior_slots(
            &expected,
            carrier.slot,
            self.bindings.get(&proof.root()).copied(),
        ) {
            return Err(invalid());
        }
        let block = self.current(span)?;
        let start = self.body.blocks[block.0].statements.len();
        self.drops_after_result_bindings(carrier.point)?;
        let emitted = &self.body.blocks[block.0].statements[start..];
        if self.current(span)? != block
            || emitted.len() != expected.len()
            || !emitted.iter().zip(expected).all(|(stmt, (slot, origin))| {
                matches!(stmt.op, ROp::Drop { owner } if owner == slot) && stmt.span == origin
            })
        {
            return Err(invalid());
        }
        Ok(())
    }
}

// TaggedTake is still the first operation on the tag-success edge. Only
// the certified two-output observation may separate it from the actual
// consumed predecessor; the nullable slot is assigned on the latter.
fn bound_result_edges(
    body: &RefinedBody,
    [active, consumed]: [BlockRef; 2],
    outside: [BlockRef; 4],
    span: Span,
    owner: Slot,
) -> bool {
    let Some((
        RTerm::Branch {
            when_true,
            when_false,
            ..
        },
        origin,
    )) = body
        .blocks
        .get(active.0)
        .and_then(|b| b.terminator.as_ref())
    else {
        return false;
    };
    let distinct = std::collections::BTreeSet::from([active, *when_true, *when_false, consumed]);
    *origin == span
        && distinct.len() == 4
        && outside.iter().all(|b| !distinct.contains(b))
        && body.blocks.get(consumed.0).is_some_and(|b| b.origin == Some(span))
        && [*when_true, *when_false].iter().all(|arm| {
            matches!(body.blocks.get(arm.0).and_then(|b| b.terminator.as_ref()),
                Some((RTerm::Goto(target), site)) if *target == consumed && *site == span)
        })
        && distinct.iter().all(|block| {
            body.blocks[block.0].statements.iter().skip(usize::from(*block == active))
                .all(|stmt| !matches!(stmt.op, ROp::TaggedTake {owner: actual, ..} | ROp::Drop { owner: actual } if actual == owner))
        })
}

fn distinct_prior_slots(expected: &[(Slot, Span)], carrier: Slot, root: Option<Slot>) -> bool {
    let mut slots = std::collections::BTreeSet::from([carrier]);
    slots.extend(root);
    let mut origins = std::collections::HashSet::new();
    expected
        .iter()
        .all(|&(slot, origin)| slots.insert(slot) && origins.insert(origin))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lang_frontend::source::SourceMap;

    #[test]
    fn when_resource_bound_result_requires_both_real_inner_exits() {
        let mut sources = SourceMap::new();
        let source = sources.add_source("join.ko", "ab").unwrap();
        let site = sources.span(source, 0, 1).unwrap();
        let other = sources.span(source, 1, 2).unwrap();
        let mut body = RefinedBody::default();
        let outside = std::array::from_fn(|_| body.block());
        let [active, yes, no, exit] = std::array::from_fn(|_| body.block());
        body.blocks[active.0].terminator = Some((
            RTerm::Branch {
                condition: Slot(1),
                when_true: yes,
                when_false: no,
            },
            site,
        ));
        body.blocks[exit.0].origin = Some(site);
        for arm in [yes, no] {
            body.blocks[arm.0].terminator = Some((RTerm::Goto(exit), site));
        }
        let check = |body: &RefinedBody, span| {
            bound_result_edges(body, [active, exit], outside, span, Slot(0))
        };
        assert!(check(&body, site));
        assert!(!check(&body, other));
        for target in [outside[0], yes, active] {
            body.blocks[no.0].terminator = Some((RTerm::Goto(target), site));
            assert!(!check(&body, site));
        }
        body.blocks[no.0].terminator = Some((RTerm::Return(None), site));
        assert!(!check(&body, site));
    }

    #[test]
    fn when_resource_prior_slots_exclude_aliases_and_duplicate_origins() {
        let mut sources = SourceMap::new();
        let source = sources.add_source("prior.ko", "ab").unwrap();
        let a = sources.span(source, 0, 1).unwrap();
        let b = sources.span(source, 1, 2).unwrap();
        let distinct =
            |second| distinct_prior_slots(&[(Slot(2), b), second], Slot(0), Some(Slot(1)));
        assert!(distinct((Slot(3), a)));
        for invalid in [(Slot(0), a), (Slot(1), a), (Slot(2), a), (Slot(3), b)] {
            assert!(!distinct(invalid));
        }
    }
}
