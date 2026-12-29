//! Private, test-only bridge candidate. No normal ownership product or SSA
//! authority is exported. A typed element descriptor is an address obligation,
//! not evidence that a native bounds check ran.
use super::*;
use crate::ownership_checking::ValidatedCompilationUnitOwnership;
use crate::source::SourceId;

struct Sealed {
    candidate: Candidate,
    source: SourceId,
    marker: Span,
    owner_origin: Span,
    action_order: [usize; 2],
    validated: ValidatedCompilationUnitOwnership,
}

fn seal_inputs(
    probe: &ProbeInputs<'_, '_>,
    watch: &Watch,
    product: CompilationUnitOwnership,
) -> Option<Sealed> {
    if !watch.enabled
        || !Arc::ptr_eq(
            watch.product_owner.as_ref()?,
            product.mixed_loop_analysis_owner(),
        )
        || !product.is_compatible_with(probe.typed)
        || !Arc::ptr_eq(&watch.index.analysis, probe.typed.types().analysis_owner())
    {
        return None;
    }
    let [(marker, Some(candidate))] = watch.observations.as_slice() else {
        return None;
    };
    let candidate = *candidate;
    let [(initializer, Some(committed))] = watch.committed.iter().collect::<Vec<_>>()[..] else {
        return None;
    };
    let [(planned_initializer, Some(planned_address))] =
        watch.planned_addresses.iter().collect::<Vec<_>>()[..]
    else {
        return None;
    };
    if *initializer != candidate.initializer
        || *committed != candidate
        || *planned_initializer != candidate.initializer
        || *planned_address != candidate.address.expression().expression()
        || candidate.conflicting_move_control
    {
        return None;
    }
    let unit = candidate.owner.source_unit();
    let names = probe.names.names();
    let row = names.source_units().get(unit.index())?;
    let indexed_source = names.index().source_units().get(unit.index())?;
    if row.source_unit() != unit || indexed_source.id() != unit {
        return None;
    }
    let source = indexed_source.source_id();
    let [input] = probe
        .inputs
        .iter()
        .filter(|input| input.source_id() == source)
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let parsed = input.parsed();
    if parsed.source_id() != source {
        return None;
    }
    let owner = row
        .resolution()
        .symbols()
        .get(candidate.owner.symbol().index())?;
    let actual_binding = row
        .resolution()
        .symbols()
        .get(candidate.binding.symbol().index())?;
    let owner_origin = owner.span();
    if owner.id() != candidate.owner.symbol()
        || actual_binding.id() != candidate.binding.symbol()
        || owner_origin.source_id() != source
        || actual_binding.span().source_id() != source
        || marker.source_id() != source
        || candidate.function.source_unit() != unit
        || candidate.output.source_unit() != unit
        || candidate.binding.source_unit() != unit
    {
        return None;
    }
    // Exact source-local actual descriptors, including the constant index as
    // authored, not a globally reassigned expression number or guessed field.
    let [middle, leaf] = candidate.fields;
    let address = candidate.address;
    if leaf.expression() != candidate.initializer
        || middle.receiver() != UnitAggregateProjectionReceiver::Expression(address.expression())
        || leaf.receiver() != UnitAggregateProjectionReceiver::Expression(middle.expression())
        || watch.index.elements.get(&address.expression()) != Some(&Some(address))
        || watch.index.fields.get(&middle.expression()) != Some(&Some(middle))
        || watch.index.fields.get(&leaf.expression()) != Some(&Some(leaf))
    {
        return None;
    }
    for id in [
        candidate.formation,
        candidate.initializer,
        address.expression(),
        address.receiver(),
        address.index(),
        middle.expression(),
    ] {
        if id.source_unit() != unit
            || parsed
                .ast()
                .expressions()
                .get(id.expression())
                .ok()?
                .span()
                .source_id()
                != source
        {
            return None;
        }
    }
    let index_node = parsed
        .ast()
        .expressions()
        .get(address.index().expression())
        .ok()?;
    if probe
        .sources
        .slice(index_node.span())
        .ok()?
        .parse::<u32>()
        .ok()?
        != candidate.index
    {
        return None;
    }
    let [binding] = product.borrow_results().bindings() else {
        return None;
    };
    let [end] = product.borrow_results().ends() else {
        return None;
    };
    let point = UnitDropPoint::AfterStatement(candidate.output);
    if binding.binding() != candidate.binding
        || binding.initializer() != candidate.initializer
        || binding.marker_span() != *marker
        || binding.storage() != BorrowBindingStorage::BorrowedStorage
        || binding.parent().is_some()
        || binding.source_loan().is_some()
        || binding.upstream_range_source().is_some()
        || binding.is_cursor()
        || !matches!(binding.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == candidate.owner)
        || end.binding() != candidate.binding
        || end.point() != point
        || product
            .formed_owned_locals()
            .iter()
            .filter(|root| **root == candidate.owner)
            .count()
            != 1
    {
        return None;
    }
    let [drop] = product
        .drops()
        .iter()
        .filter(|row| row.target() == UnitDropTarget::Named(candidate.owner))
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    if drop.point() != point
        || drop.value_origin() != owner_origin
        || drop.is_conditional_temporary()
    {
        return None;
    }
    let [catalog] = product
        .loan_action_observations()
        .iter()
        .filter(|row| row.source() == unit)
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let [end_index] = catalog
        .actions()
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            matches!(row, UnitLoanAction::BorrowBindingEnd(actual) if actual == end).then_some(i)
        })
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let [drop_index] = catalog.actions().iter().enumerate().filter_map(|(i,row)| matches!(row, UnitLoanAction::Cleanup { point: actual_point, action: UnitIterationCleanupAction::Drop(actual) } if *actual_point == point && actual == drop).then_some(i)).collect::<Vec<_>>()[..] else { return None; };
    if end_index >= drop_index {
        return None;
    }
    let validated = product.validate().ok()?;
    Some(Sealed {
        candidate,
        source,
        marker: *marker,
        owner_origin,
        action_order: [end_index, drop_index],
        validated,
    })
}

// The feature-only consumer gets a scoped read-only evidence projection, not
// the validated ownership product or any normal lowering/publication authority.
#[cfg(feature = "loan-observation-test-support")]
#[doc(hidden)]
pub struct Brx04PrivateProjection<'probe> {
    sealed: &'probe Sealed,
}

#[cfg(feature = "loan-observation-test-support")]
impl Brx04PrivateProjection<'_> {
    #[must_use]
    pub fn owner(&self) -> UnitSymbolId {
        self.sealed.candidate.owner
    }
    #[must_use]
    pub fn binding(&self) -> UnitSymbolId {
        self.sealed.candidate.binding
    }
    #[must_use]
    pub fn function(&self) -> UnitItemId {
        self.sealed.candidate.function
    }
    #[must_use]
    pub fn formation(&self) -> UnitExpressionId {
        self.sealed.candidate.formation
    }
    #[must_use]
    pub fn initializer(&self) -> UnitExpressionId {
        self.sealed.candidate.initializer
    }
    #[must_use]
    pub fn address(&self) -> UnitElementPlaceDescriptor {
        self.sealed.candidate.address
    }
    #[must_use]
    pub fn fields(&self) -> &[UnitAggregateProjectionDescriptor; 2] {
        &self.sealed.candidate.fields
    }
    #[must_use]
    pub fn index(&self) -> u32 {
        self.sealed.candidate.index
    }
    #[must_use]
    pub fn source(&self) -> SourceId {
        self.sealed.source
    }
    #[must_use]
    pub fn marker(&self) -> Span {
        self.sealed.marker
    }
    #[must_use]
    pub fn owner_origin(&self) -> Span {
        self.sealed.owner_origin
    }
    #[must_use]
    pub fn output(&self) -> UnitStatementId {
        self.sealed.candidate.output
    }
    #[must_use]
    pub fn action_order(&self) -> [usize; 2] {
        self.sealed.action_order
    }
    #[must_use]
    pub fn binding_fact(
        &self,
    ) -> &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget> {
        &self
            .sealed
            .validated
            .ownership()
            .borrow_results()
            .bindings()[0]
    }
    #[must_use]
    pub fn end_point(&self) -> UnitDropPoint {
        self.sealed.validated.ownership().borrow_results().ends()[0].point()
    }
    #[must_use]
    pub fn owner_drop(&self) -> &crate::ownership_checking::UnitDropFact {
        self.sealed
            .validated
            .ownership()
            .drops()
            .iter()
            .find(|row| row.target() == UnitDropTarget::Named(self.owner()))
            .expect("one sealed actual owner retirement")
    }
}

/// Observe only one actual opt-in BR-X04 acquisition and its completed planner
/// handoff. The function owns the analysis invocation and never accepts a
/// caller-supplied ownership product. The callback receives a borrowed,
/// unconstructible projection after the scoped checker watch has been closed.
/// No validated product escapes; the facts are not normal SSA authority.
/// Returns false if the actual source/product did not prove the exact slice.
#[cfg(feature = "loan-observation-test-support")]
#[doc(hidden)]
pub fn with_brx04_private_projection(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    inspect: impl for<'probe> FnOnce(Brx04PrivateProjection<'probe>),
) -> Result<bool, OwnershipCheckingError> {
    let probe = ProbeInputs {
        sources,
        inputs,
        names,
        typed,
        environment,
    };
    let (product, watch) = capture_inputs(&probe, true, None)?;
    let Some(sealed) = seal_inputs(&probe, &watch, product) else {
        return Ok(false);
    };
    inspect(Brx04PrivateProjection { sealed: &sealed });
    Ok(true)
}

/// Observe one actual sealed BR-X04 product through the query-only lowering
/// vocabulary. The ordinary source/analysis factory is checked inside this
/// scope; neither its view nor the raw/validated ownership product is exposed.
/// This test-feature callback cannot be used by the default native entry.
/// False means the private proof or full source/analysis factory refused.
#[cfg(feature = "loan-observation-test-support")]
#[doc(hidden)]
pub fn with_brx04_private_lowering_facts(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    environment: &TypeEnvironment,
    typed: &ValidatedCompilationUnitTypes,
    inspect: impl for<'probe> FnOnce(
        Brx04PrivateProjection<'probe>,
        &'probe dyn crate::ownership_checking::UnitLoweringFacts,
    ),
) -> Result<bool, OwnershipCheckingError> {
    let mut visited = false;
    let sealed =
        with_brx04_private_projection(sources, inputs, names, environment, typed, |projection| {
            let Ok(view) = crate::ownership_checking::owned_compilation_unit_view(
                sources,
                inputs,
                names,
                environment,
                typed,
                &projection.sealed.validated,
            ) else {
                return;
            };
            // Borrow only the sealed factory's query provider. The higher-ranked
            // callback cannot return a reference (or an ordinary view).
            inspect(projection, view.ownership());
            visited = true;
        })?;
    Ok(sealed && visited)
}

#[cfg(all(test, feature = "loan-observation-test-support"))]
#[test]
fn brx04_feature_lowering_facts_is_scoped_and_matches_actual_projection() {
    for split in [false, true] {
        let fixture = fixture_for(ORIGINAL, split);
        let inputs = fixture.inputs();
        let ast = fixture.parsed[usize::from(split)].ast();
        let [marker] = ast
            .items()
            .iter()
            .filter_map(|(_, node)| {
                let Item::Variable {
                    kind: VariableKind::BorrowVal(marker),
                    ..
                } = node.payload()
                else {
                    return None;
                };
                Some(*marker)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual ordinary BorrowVal marker");
        };
        let code = crate::diagnostic::codes::catalog()
            .unwrap()
            .resolve(crate::diagnostic::codes::INVALID_BORROW_CONTRACT)
            .unwrap();
        let assert_ordinary_refused = || {
            let ordinary = fixture.shared();
            assert_eq!(
                ordinary
                    .diagnostics()
                    .iter()
                    .filter(|row| row.code() == code && row.primary_span() == marker)
                    .count(),
                1
            );
            assert!(ordinary.borrow_results().bindings().is_empty());
            assert!(ordinary.validate().is_err());
        };
        let mut visited = false;
        assert_ordinary_refused();
        assert!(
            with_brx04_private_lowering_facts(
                &fixture.sources,
                &inputs,
                &fixture.names,
                &fixture.environment,
                &fixture.typed,
                |projection, facts| {
                    visited = true;
                    assert_eq!(projection.marker(), marker);
                    let [binding] = facts.borrow_results().bindings() else {
                        panic!("one actual scoped binding");
                    };
                    let [end] = facts.borrow_results().ends() else {
                        panic!("one actual scoped End");
                    };
                    assert!(std::ptr::eq(binding, projection.binding_fact()));
                    assert_eq!(end.binding(), projection.binding());
                    assert_eq!(end.point(), projection.end_point());
                    assert!(
                        facts
                            .drops()
                            .iter()
                            .any(|row| std::ptr::eq(row, projection.owner_drop()))
                    );
                    assert_ordinary_refused();
                },
            )
            .unwrap()
        );
        assert!(visited);
        assert_ordinary_refused();
    }
    let adjacent = ORIGINAL.replace("source[0]", "source[0 + 0]");
    let fixture = fixture_for(&adjacent, false);
    assert!(
        !with_brx04_private_lowering_facts(
            &fixture.sources,
            &fixture.inputs(),
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            |_, _| panic!("unapproved shape cannot obtain scoped facts"),
        )
        .unwrap()
    );
}

#[cfg(all(test, feature = "loan-observation-test-support"))]
#[test]
fn brx04_feature_projection_is_exact_scoped_and_never_published() {
    for split in [false, true] {
        for index in [0, 1] {
            let text = ORIGINAL.replace("source[0]", &format!("source[{index}]"));
            let fixture = fixture_for(&text, split);
            let inputs = fixture.inputs();
            let mut visited = false;
            assert!(fixture.shared().validate().is_err());
            assert!(
                with_brx04_private_projection(
                    &fixture.sources,
                    &inputs,
                    &fixture.names,
                    &fixture.environment,
                    &fixture.typed,
                    |proof| {
                        visited = true;
                        assert_eq!(proof.index(), index);
                        assert_eq!(
                            proof.source(),
                            fixture.parsed[usize::from(split)].source_id()
                        );
                        assert_eq!(proof.owner(), fixture.local(usize::from(split), "source"));
                        assert_eq!(proof.binding(), fixture.local(usize::from(split), "live"));
                        assert_eq!(
                            proof.address().expression().source_unit(),
                            proof.owner().source_unit()
                        );
                        assert_eq!(
                            proof.fields()[0].receiver(),
                            UnitAggregateProjectionReceiver::Expression(
                                proof.address().expression()
                            )
                        );
                        assert_eq!(
                            proof.fields()[1].receiver(),
                            UnitAggregateProjectionReceiver::Expression(
                                proof.fields()[0].expression()
                            )
                        );
                        assert_eq!(proof.binding_fact().binding(), proof.binding());
                        assert_eq!(proof.binding_fact().initializer(), proof.initializer());
                        assert_eq!(
                            proof.end_point(),
                            UnitDropPoint::AfterStatement(proof.output())
                        );
                        assert_eq!(proof.owner_drop().point(), proof.end_point());
                        assert_eq!(proof.owner_drop().value_origin(), proof.owner_origin());
                        assert!(proof.action_order()[0] < proof.action_order()[1]);
                        // The same ordinary Unit still refuses even during inspection.
                        assert!(fixture.shared().validate().is_err());
                    }
                )
                .unwrap()
            );
            assert!(visited);
            assert!(fixture.shared().validate().is_err());
        }
    }
    let adjacent = ORIGINAL.replace("source[0]", "source[0 + 0]");
    let fixture = fixture_for(&adjacent, false);
    let inputs = fixture.inputs();
    assert!(
        !with_brx04_private_projection(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            |_| panic!("unapproved shape must not project")
        )
        .unwrap()
    );
}

#[cfg(test)]
fn seal(fixture: &Fixture, watch: &Watch, product: CompilationUnitOwnership) -> Option<Sealed> {
    let inputs = fixture.inputs();
    seal_inputs(
        &ProbeInputs {
            sources: &fixture.sources,
            inputs: &inputs,
            names: &fixture.names,
            typed: &fixture.typed,
            environment: &fixture.environment,
        },
        watch,
        product,
    )
}

#[test]
fn brx04_sealed_private_handoff_requires_completed_actual_address_and_source() {
    for split in [false, true] {
        for index in [0, 1] {
            let text = ORIGINAL.replace("source[0]", &format!("source[{index}]"));
            let fixture = fixture_for(&text, split);
            let (product, mut watch) = capture(&fixture, true, None);
            let sealed = seal(&fixture, &watch, product.clone()).expect("actual scoped proof");
            assert_eq!(sealed.candidate.index, index);
            assert_eq!(
                sealed.source,
                fixture.parsed[usize::from(split)].source_id()
            );
            assert_eq!(sealed.marker.source_id(), sealed.source);
            assert_eq!(sealed.owner_origin.source_id(), sealed.source);
            assert!(sealed.action_order[0] < sealed.action_order[1]);
            assert!(sealed.validated.ownership().is_same_analysis(&product));
            // A fresh ordinary product, even with the same typed Unit, lacks
            // the scoped actual binding/cleanup and is not accepted.
            assert!(seal(&fixture, &watch, fixture.shared()).is_none());
            let (other_product, other_watch) = capture(&fixture, true, None);
            assert!(other_product.clone().validate().is_ok());
            assert!(!other_product.is_same_analysis(&product));
            assert!(seal(&fixture, &watch, other_product).is_none());
            assert!(seal(&fixture, &other_watch, product.clone()).is_none());
            let foreign = fixture_for(&text, split);
            let (foreign_product, foreign_watch) = capture(&foreign, true, None);
            assert_ne!(
                foreign.parsed[usize::from(split)].source_id(),
                sealed.source
            );
            assert!(seal(&foreign, &watch, foreign_product).is_none());
            assert!(seal(&fixture, &foreign_watch, product.clone()).is_none());
            // Missing and ambiguous completion cannot be substituted with the
            // real typed descriptor or the still valid ownership rows.
            let planned = watch
                .planned_addresses
                .remove(&sealed.candidate.initializer)
                .unwrap()
                .unwrap();
            assert!(seal(&fixture, &watch, product.clone()).is_none());
            unique(
                &mut watch.planned_addresses,
                sealed.candidate.initializer,
                planned,
            );
            unique(
                &mut watch.planned_addresses,
                sealed.candidate.initializer,
                planned,
            );
            assert!(seal(&fixture, &watch, product).is_none());
        }
    }
}
