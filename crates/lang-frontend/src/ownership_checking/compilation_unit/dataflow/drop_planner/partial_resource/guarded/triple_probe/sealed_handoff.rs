//! Private CF-X02 sealed handoff shape, deliberately unpublished until the
//! third guarded column has a real Refine consumer. The marker rows are the
//! checked planner's actual rows; validation never removes them.
use super::*;
use crate::ownership_checking::{
    PreparedGuardedComplementaryResource, PreparedGuardedThirdSibling, PreparedPartialResource,
    PreparedResourceColumn,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct SealedHandoff {
    proof: Proof,
    third: PreparedGuardedThirdSibling,
    markers: [UnitOwnershipDeferredFact; 2],
    output_cleanup: UnitDropFact,
}

impl SealedHandoff {
    fn third_from_proof(proof: &Proof) -> Option<PreparedGuardedThirdSibling> {
        let plan = &proof.source;
        let movement = proof.moves[2];
        let Cleanup::Carrier {
            root,
            lexical_rank: rank,
        } = proof.cleanup[0]
        else {
            return None;
        };
        if root != plan.roots[3]
            || root != movement.root
            || rank != 3
            || plan.calls[2] != movement.call
            || plan.arguments[2] != movement.argument
        {
            return None;
        }
        Some(PreparedGuardedThirdSibling {
            root,
            formation: plan.formations[3],
            origin: plan.origins[3],
            call: movement.call,
            argument: movement.argument,
            callee: movement.target,
            sibling: proof.sources[2],
            arm: plan.arms[2],
            rank,
            inner_arms: [plan.arms[0], plan.arms[1]],
            output_argument: plan.output_arg,
        })
    }

    // Only the actual joint observer's after-return path can construct this.
    // The open diagnostic Proof is not itself a transport capability.
    pub(super) fn from_actual(
        checker: &Checker<'_>,
        proof: Proof,
        markers: [UnitOwnershipDeferredFact; 2],
        checked: &[UnitDropFact],
    ) -> Option<Self> {
        let source = &proof.source;
        let mut actual_output = checked.iter().copied().filter(|drop| {
            drop.point() == UnitDropPoint::CallReturn(source.output)
                && drop.target() == UnitDropTarget::Temporary(source.output_arg)
        });
        let output_cleanup = actual_output.next()?;
        if actual_output.next().is_some() {
            return None;
        }
        let third = Self::third_from_proof(&proof)?;
        let candidate = Self {
            proof,
            third,
            markers,
            output_cleanup,
        };
        candidate
            .matches_checked_rows(checker, &markers, checked)
            .then_some(candidate)
    }

    pub(super) fn prepared(&self, checker: &Checker<'_>) -> Option<PreparedPartialResource> {
        let p = &self.proof.source;
        let [a, b, _] = self.proof.moves;
        let receipt = PreparedPartialResource {
            #[cfg(any(test, feature = "e2-two-source-test-support"))]
            pending_factory: None,
            guarded: Some(PreparedGuardedComplementaryResource {
                third: Some(self.third),
                outer_marker: self.markers[1],
                conditions: p.conditions,
                selectors: p.selectors,
                formations: [p.formations[0], p.formations[1], p.formations[2]],
                roots: [p.roots[0], p.roots[1], p.roots[2]],
                origins: [p.origins[0], p.origins[1], p.origins[2]],
                output: p.output,
                false_arm: Some(p.arms[2]),
                false_local: None,
            }),
            callable: p.callable,
            control: p.controls[0],
            marker: self.markers[0],
            reinit: None,
            returned: p.returned,
            propagation: None,
            propagation_drops: Vec::new(),
            late_peer_closes: None,
            third_acquisition: None,
            acquisitions: None,
            inter_acquisition_drop: None,
            suffix_errors: None,
            early: None,
            absent_arm: 0,
            additional: Some(PreparedResourceColumn {
                root: b.root,
                original: p.origins[2],
                resource: p.resource,
                call: b.call,
                argument: b.argument,
                callee: b.target,
                propagation: None,
                error_drop: None,
                rank: 0,
                split: None,
                opposite: true,
            }),
            root: a.root,
            original: p.origins[0],
            resource: p.resource,
            call: a.call,
            argument: a.argument,
            callee: a.target,
            preceding: 3,
            ordinary: vec![self.proof.sentinel],
        };
        receipt
            .validates_with_constructions(p.controls[0], checker.typed, |id| {
                checker.construction_descriptors.get(&id)
            })
            .then_some(receipt)
    }

    #[cfg(test)]
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn proof(
        &self,
    ) -> &Proof {
        &self.proof
    }

    fn matches_checked_rows(
        &self,
        checker: &Checker<'_>,
        markers: &[UnitOwnershipDeferredFact],
        checked: &[UnitDropFact],
    ) -> bool {
        let plan = &self.proof.source;
        // The checked sequence must be the two exact ResourceLifetime
        // markers, in actual inner/outer merge order and qualified source.
        if markers != self.markers
            || self.markers != plan.controls.map(marker)
            || Self::third_from_proof(&self.proof) != Some(self.third)
            || !self.proof.validates(checker, self.markers)
        {
            return false;
        }
        let ast = checker.parsed.ast();
        let Ok(callable) = ast.items().get(plan.callable.item()) else {
            return false;
        };
        let body_span = callable.span();
        let Ok(literal) = ast.expressions().get(plan.output_arg.expression()) else {
            return false;
        };
        let arg_span = literal.span();
        let call_return = UnitDropPoint::CallReturn(plan.output);
        let lexical_return = UnitDropPoint::ControlTransfer(plan.returned);
        let temporary = UnitDropTarget::Temporary(plan.output_arg);
        if self.output_cleanup != UnitDropFact::new(call_return, temporary, arg_span) {
            return false;
        }
        // There are no other ordinary retirements within this exact maker.
        // Authenticated output retirement precedes the sentinel at lexical
        // return; three remaining carrier ranks are not synthetic DropFacts.
        checked
            .iter()
            .copied()
            .filter(|drop| {
                let at = drop.value_origin();
                matches!(drop.target(),UnitDropTarget::Named(root) if plan.roots.contains(&root))
                    || drop.target() == temporary
                    || drop.point() == call_return
                    || drop.point() == lexical_return
                    || (at.source_id() == body_span.source_id()
                        && at.start() >= body_span.start()
                        && at.end() <= body_span.end())
            })
            .eq([self.output_cleanup, self.proof.sentinel])
    }

    #[cfg(test)]
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn assert_source_boundary(
        &self,
        fixture: &crate::ownership_checking::compilation_unit::formed_tests::Fixture,
        checker: &Checker<'_>,
    ) {
        use crate::ownership_checking::handoff::guarded_third::{
            SourceConstructions, source_matches,
        };
        let inputs = fixture.inputs();
        let plan = &self.proof.source;
        let targets = self.proof.moves.map(|movement| movement.target);
        let constructions = checker.construction_descriptors;
        let validate = |inputs: &[crate::name_resolution::SourceUnitInput<'_>],
                        plan: &SourcePlan,
                        targets: [UnitCallableTarget; 3],
                        sinks: [SourceUnitId; 3],
                        markers: [UnitOwnershipDeferredFact; 2],
                        rows: &SourceConstructions| {
            source_matches(
                &fixture.sources,
                inputs,
                &fixture.names,
                &fixture.environment,
                (fixture.typed.types(), rows),
                plan,
                (targets, sinks, markers),
            )
        };
        let sinks = self.proof.sources;
        assert!(validate(
            &inputs,
            plan,
            targets,
            sinks,
            self.markers,
            constructions
        ));
        assert!(
            !validate(
                &inputs[..3],
                plan,
                targets,
                sinks,
                self.markers,
                constructions
            ),
            "missing actual rooted source registry"
        );
        // Actual per-source descriptor identities, not reconstructed typed
        // rows. A missing key or wrong descriptor under a real key cannot
        // authenticate the formation, even when its type is unchanged.
        let mut wrong = constructions.clone();
        let removed = wrong.remove(&plan.formations[0]).unwrap();
        assert_eq!(removed.expression(), plan.formations[0]);
        assert!(!validate(
            &inputs,
            plan,
            targets,
            sinks,
            self.markers,
            &wrong
        ));
        let different = wrong.get(&plan.formations[1]).unwrap().clone();
        assert_eq!(different.result_type(), removed.result_type());
        assert!(wrong.insert(plan.formations[0], different).is_none());
        assert!(!validate(
            &inputs,
            plan,
            targets,
            sinks,
            self.markers,
            &wrong
        ));
        for mutation in 0..11 {
            let mut changed = plan.clone();
            let mut wrong_targets = targets;
            let mut wrong_sources = sinks;
            let mut wrong_markers = self.markers;
            match mutation {
                0 => changed.roots.swap(1, 3),
                1 => changed.formations.swap(0, 2),
                2 => changed.origins.swap(2, 3),
                3 => changed.selectors.swap(0, 1),
                4 => changed.arms.swap(1, 2),
                5 => changed.arguments.swap(0, 2),
                6 => changed.output_arg = changed.arguments[0],
                7 => wrong_targets.swap(1, 2),
                8 => wrong_sources.swap(0, 2),
                9 => wrong_markers.swap(0, 1),
                10 => {
                    changed.resource = fixture
                        .typed
                        .types()
                        .types()
                        .builtin(BuiltinType::String)
                        .unwrap()
                }
                _ => unreachable!(),
            }
            assert!(
                !validate(
                    &inputs,
                    &changed,
                    wrong_targets,
                    wrong_sources,
                    wrong_markers,
                    constructions,
                ),
                "independent source-boundary mutation {mutation}"
            );
        }
    }

    #[cfg(test)]
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn assert_actual_handoff_controls(
        &self,
        checker: &Checker<'_>,
        markers: &[UnitOwnershipDeferredFact],
        checked: &[UnitDropFact],
    ) {
        assert!(self.matches_checked_rows(checker, markers, checked));
        let plan = &self.proof.source;
        assert_eq!(
            self.markers,
            [marker(plan.controls[0]), marker(plan.controls[1])]
        );
        let mut wrong = self.clone();
        wrong.third.argument = plan.arguments[0];
        assert!(!wrong.matches_checked_rows(checker, markers, checked));
        let mut wrong = self.clone();
        wrong.third.callee = self.proof.moves[0].target;
        assert!(!wrong.matches_checked_rows(checker, markers, checked));
        let mut wrong = self.clone();
        wrong.third.rank = 2;
        assert!(!wrong.matches_checked_rows(checker, markers, checked));
        let [output, sentinel] = [self.output_cleanup, self.proof.sentinel];
        let actual_indices = |row| {
            let [index] = checked
                .iter()
                .enumerate()
                .filter_map(|(i, actual)| (*actual == row).then_some(i))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual sealed ordinary row")
            };
            index
        };
        let first = actual_indices(output);
        let last = actual_indices(sentinel);
        assert!(first < last);
        // Exercise the same reauthentication path with actual source/row
        // replacements. Never manufacture a successful receipt.
        for mutation in 0..10 {
            let mut deferred = markers.to_vec();
            let mut drops = checked.to_vec();
            match mutation {
                0 => {
                    let _ = deferred.pop();
                }
                1 => deferred.swap(0, 1),
                2 => deferred[1] = deferred[0],
                3 => {
                    drops.remove(first);
                }
                4 => drops.swap(first, last),
                5 => drops.insert(last, sentinel),
                6 => drops[first] = output.with_conditional_temporary(true),
                7 => {
                    drops[first] =
                        UnitDropFact::new(output.point(), output.target(), sentinel.value_origin())
                }
                8 => drops.insert(
                    first,
                    UnitDropFact::new(
                        UnitDropPoint::ControlTransfer(plan.returned),
                        UnitDropTarget::Named(plan.roots[3]),
                        plan.origins[3],
                    ),
                ),
                9 => drops.insert(
                    first,
                    UnitDropFact::new(
                        UnitDropPoint::AfterExpression(plan.formations[0]),
                        UnitDropTarget::Temporary(plan.formations[0]),
                        checker
                            .parsed
                            .ast()
                            .expressions()
                            .get(plan.formations[0].expression())
                            .unwrap()
                            .span(),
                    ),
                ),
                _ => unreachable!(),
            }
            assert!(
                !self.matches_checked_rows(checker, &deferred, &drops),
                "sealed handoff corruption {mutation}"
            );
        }
        println!(
            "CF-X02 staged exact ordinary cleanup {:?}, actual markers {:?}",
            [output, sentinel],
            self.markers
        );
    }
}
