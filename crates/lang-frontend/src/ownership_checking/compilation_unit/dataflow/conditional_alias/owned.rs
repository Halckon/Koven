//! The owned alias records a move and terminal retirement, not a capture loan.
use super::*;

impl Scope {
    pub(super) fn owned_arm(&mut self, index: usize, flows: &Flows, state: &State) {
        let arm = &self.site.arms[index];
        let other = &self.site.arms[1 - index];
        let accepted = flows.breaks.is_none()
            && flows.continues.is_none()
            && state.moved.get(&arm.source) == Some(&arm.origin)
            && (self.site.same_owned_source() || !state.moved.contains_key(&other.source))
            && state
                .closure_captures
                .get(&arm.formation)
                .is_some_and(|children| children.is_empty())
            && !state.closure_captures.contains_key(&other.formation)
            && state
                .loans
                .iter()
                .all(|loan| loan.owner != ActiveLoanOwner::Closure(arm.formation));
        self.invalid |= !accepted || self.moves[index].replace(arm.origin).is_some();
    }

    pub(super) fn retains_arms(&self, state: &State) -> bool {
        match self.site.capture {
            CapturePolicy::Shared => self.live_pair(state).is_some(),
            CapturePolicy::Owned => self.site.arms.iter().zip(self.moves).all(|(arm, origin)| {
                origin == Some(arm.origin)
                    && state.moved.get(&arm.source).is_some_and(|span| {
                        *span == arm.origin
                            || (self.site.same_owned_source()
                                && self
                                    .site
                                    .arms
                                    .iter()
                                    .any(|candidate| candidate.origin == *span))
                    })
                    && state
                        .closure_captures
                        .get(&arm.formation)
                        .is_some_and(|children| children.is_empty())
                    && state
                        .loans
                        .iter()
                        .all(|loan| loan.owner != ActiveLoanOwner::Closure(arm.formation))
            }),
        }
    }
}

impl Checker<'_> {
    pub(super) fn finish_owned_alias(
        &mut self,
        site: Site,
        moves: [Option<Span>; 2],
        checked: &Result<Flows, super::super::OwnershipCheckingError>,
        valid: bool,
    ) {
        let witness = (|| {
            let flows = checked.as_ref().ok()?;
            let [Some(left), Some(right)] = moves else {
                return None;
            };
            (valid && flows.next.is_some() && flows.breaks.is_none() && flows.continues.is_none())
                .then(|| OwnedWitness {
                    site: site.clone(),
                    moves: [left, right],
                })
        })();
        self.conditional_alias
            .owned_complete
            .entry(site.call)
            .and_modify(|prior| {
                if prior.as_ref() != witness.as_ref() {
                    *prior = None;
                }
            })
            .or_insert(witness);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ownership_checking::compilation_unit::formed_tests::Fixture;

    const OWNED_ALIAS: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flag: Boolean) { var f: move () -> Unit = if (flag) (move { read(xs) }) else (move { read(ys) })\nval g = f\nval used = g() }";

    #[test]
    fn original_owned_move_alias_observes_distinct_true_moves_and_direct_retirement() {
        use crate::ownership_checking::{UnitDropPoint, UnitDropTarget};
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("owned-move-alias.ko", OWNED_ALIAS, rooted);
            let shared = fixture.shared();
            assert!(shared.clone().validate().is_ok());
            let raw = fixture.dataflow(&fixture.parts(&shared));
            assert!(raw.deferred.is_empty());
            let [receipt] = raw.owned_conditional_aliases.as_slice() else {
                panic!(
                    "exact per-arm semantic move/transfer/call proof; {:?}",
                    raw.drops
                );
            };
            let proof = &receipt.witness;
            let id = |s| UnitExpressionId::new(fixture.source(0), fixture.expression(0, s));
            assert_eq!(proof.site.call, id("g()"));
            assert_eq!(proof.site.initial, fixture.local(0, "f"));
            assert_eq!(proof.site.chosen, fixture.local(0, "g"));
            assert_ne!(proof.site.initial, proof.site.chosen);
            assert_eq!(fixture.sources.slice(proof.site.alias.unwrap().1), Ok("f"));
            assert_eq!(
                proof.site.alias.unwrap().1.start(),
                OWNED_ALIAS.find("val g = f").unwrap() + "val g = ".len()
            );
            assert!(
                !raw.drops
                    .iter()
                    .any(|row| { row.target() == UnitDropTarget::Named(proof.site.initial) }),
                "the original f is taken by g, not destroyed separately"
            );

            for (index, (name, lambda)) in
                [("xs", "move { read(xs) }"), ("ys", "move { read(ys) }")]
                    .into_iter()
                    .enumerate()
            {
                let identity = &proof.site.arms[index];
                assert_eq!(identity.formation, id(lambda));
                assert_eq!(fixture.sources.slice(proof.moves[index]), Ok(name));
                assert_eq!(identity.origin, proof.moves[index]);
                let roots = raw
                    .drops
                    .iter()
                    .filter(|fact| fact.target() == UnitDropTarget::Named(identity.source))
                    .collect::<Vec<_>>();
                let [root] = roots.as_slice() else {
                    panic!("one independent drop, only on the opposite arm");
                };
                assert_eq!(
                    root.point(),
                    UnitDropPoint::BranchExit {
                        control: proof.site.split,
                        branch: 1 - index
                    }
                );
            }
            assert!(
                raw.conditional_aliases.is_empty(),
                "no Shared receipt/child End"
            );
            let terminal = raw
                .drops
                .iter()
                .filter(|row| row.point() == UnitDropPoint::CallReturn(proof.site.call))
                .collect::<Vec<_>>();
            let [environment] = terminal.as_slice() else {
                panic!("only g's terminal drop");
            };
            assert_eq!(
                environment.target(),
                UnitDropTarget::Named(proof.site.chosen)
            );
            assert_eq!(receipt.terminal, **environment);
            for index in 0..2 {
                let handoff = &receipt.captures[index];
                let identity = &proof.site.arms[index];
                assert_eq!(handoff.formation, identity.formation);
                assert_eq!(handoff.field, 0);
                assert_eq!(handoff.source, identity.source);
                assert_eq!(
                    handoff.origin,
                    receipt.skipped.unwrap()[1 - index].value_origin()
                );
                assert_eq!(
                    receipt.skipped.unwrap()[index].target(),
                    UnitDropTarget::Named(proof.site.arms[1 - index].source)
                );
                assert_eq!(
                    raw.drops
                        .iter()
                        .filter(|row| **row == receipt.skipped.unwrap()[index])
                        .count(),
                    1
                );
            }
            assert!(
                !raw.drops
                    .iter()
                    .any(|row| matches!(row.target(), UnitDropTarget::Captured { .. }))
            );
            // The later same-root contract moves the same owner on mutually
            // exclusive arms, not twice on one path.
            let same_root = OWNED_ALIAS.replace("move { read(ys) }", "move { read(xs) }");
            let fixture =
                Fixture::standard_source("owned-move-alias-same-root.ko", &same_root, rooted);
            let shared = fixture.shared();
            assert!(shared.clone().validate().is_ok());
            let raw = fixture.dataflow(&fixture.parts(&shared));
            let [same] = raw.owned_conditional_aliases.as_slice() else {
                panic!("one same-root move receipt");
            };
            assert!(raw.conditional_aliases.is_empty());
            let site = &same.witness.site;
            assert!(site.same_owned_source());
            assert_eq!(site.chosen, fixture.local(0, "g"));
            assert_ne!(site.arms[0].formation, site.arms[1].formation);
            let [left, right] = same.witness.moves;
            assert!(left.start() < right.start());
            let original_owner_start = same_root.find("own xs:").unwrap() + "own ".len();
            for (index, moved) in [left, right].into_iter().enumerate() {
                assert_eq!(fixture.sources.slice(moved), Ok("xs"));
                assert_eq!(site.arms[index].origin, moved);
                let capture = &same.captures[index];
                assert_eq!(capture.formation, site.arms[index].formation);
                assert_eq!(capture.source, site.arms[index].source);
                assert_eq!(capture.field, 0);
                assert_eq!(capture.origin.source_id(), moved.source_id());
                assert_eq!(capture.origin.start(), original_owner_start);
                assert_eq!(fixture.sources.slice(capture.origin), Ok("xs"));
            }
            assert!(same.skipped.is_none());
            assert!(
                !raw.drops
                    .iter()
                    .any(|row| row.target() == UnitDropTarget::Named(site.arms[0].source))
            );
            assert_eq!(same.terminal.point(), UnitDropPoint::CallReturn(site.call));
            assert_eq!(same.terminal.target(), UnitDropTarget::Named(site.chosen));
            assert_eq!(
                raw.drops
                    .iter()
                    .filter(|row| **row == same.terminal)
                    .count(),
                1
            );
            for invalid in [
                OWNED_ALIAS.replace("if (flag)", "if (true)"),
                OWNED_ALIAS.replace("val g = f", "f = move {}\nval g = f"),
                OWNED_ALIAS.replace("val used = g()", "val used = g()\nval repeated = g()"),
            ] {
                let fixture =
                    Fixture::standard_source("owned-move-alias-negative.ko", &invalid, rooted);
                let shared = fixture.shared();
                assert!(
                    fixture
                        .dataflow(&fixture.parts(&shared))
                        .owned_conditional_aliases
                        .is_empty(),
                    "{invalid}"
                );
            }
        }
    }
}
