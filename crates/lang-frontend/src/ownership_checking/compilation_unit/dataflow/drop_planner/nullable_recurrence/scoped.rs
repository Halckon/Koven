mod select;

use super::*;
use crate::{
    name_resolution::{DeclarationId, SourceUnitInput},
    ownership_checking::NonNullAssertionTransferKind,
    type_checking::{CompilationUnitTypes, UnitCallTarget, UnitItemId},
};
use std::cell::RefCell;

/// Selection keys only. Never carries an owner, an action, or permission to lower.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NullableLoopSite {
    /// Qualified lexical function.
    pub owner: DeclarationId,
    /// Source-qualified lexical item.
    pub item: UnitItemId,
    /// Direct lexical callable body.
    pub scope: UnitStatementId,
    /// Selected literal null arm of the checked seed.
    pub null_seed: UnitExpressionId,
    /// Exact named provider source value and its Borrow formal.
    pub provider_source: (UnitExpressionId, UnitSymbolId),
    /// Actual provider body and current named-element read.
    pub iteration_body: (UnitStatementId, UnitExpressionId),
    /// Concrete owner's lexical root, checked constructor and its literal.
    pub backing: (UnitSymbolId, UnitExpressionId, UnitExpressionId),
    /// Checked direct reader site and declaration.
    pub reader: (UnitExpressionId, DeclarationId),
    /// Exact named List iteration.
    pub provider: UnitStatementId,
    /// The checked Boolean element binding.
    pub element: UnitSymbolId,
    /// Outer mutable nullable binding.
    pub saved: UnitSymbolId,
    /// The current concrete closure binding.
    pub current: UnitSymbolId,
    /// Its exact closure creation expression.
    pub formation: UnitExpressionId,
    /// The ordered publish and post-call replacement.
    pub writes: [UnitExpressionId; 2],
    /// The consuming assertion of the old owner.
    pub take: UnitExpressionId,
    /// The distinct old callable owner consumed at call return.
    pub old: UnitSymbolId,
    /// The checked old callable invocation.
    pub call: UnitExpressionId,
}

pub(in crate::ownership_checking::compilation_unit) struct Request {
    site: NullableLoopSite,
    result: RefCell<Option<Predecessor>>,
}

impl Request {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn arm(
        &self,
        checker: &mut Checker<'_>,
    ) {
        // Only the private source selector constructs Request. Re-anchor
        // it to the actual Checker input; nothing is trusted from the caller.
        let s = self.site;
        if s.item.source_unit() != checker.source_unit
            || checker.typed.sequential_iteration(s.provider).is_none()
            || !checker.parsed.roots().contains(&s.item.item())
        {
            return;
        }
        *checker.nullable_recurrence.get_mut() = Some(Box::new(Watch {
            site: Site {
                provider: s.provider,
                binding: s.element,
                saved: s.saved,
                current: s.current,
                formation: s.formation,
                writes: s.writes,
            },
            commits: [None; 2],
            cleanup: None,
            carried_exit: None,
            overwrite: None,
        }));
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn collect(
        &self,
        checker: &mut Checker<'_>,
    ) {
        if let Some(watch) = checker.nullable_recurrence.get_mut().take() {
            *self.result.borrow_mut() = (*watch).consume();
        }
    }
}

/// One immutable named-body proof sealed from the same fully checked Unit.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealedNullableLoop {
    site: NullableLoopSite,
    normal: [(UnitDropPoint, Action); 2],
    carried_exit: [(UnitDropPoint, Action); 4],
    overwrite: (UnitExpressionId, UnitExpressionId, UnitDropFact),
}

impl SealedNullableLoop {
    /// The source-qualified selection consumed by named lowering.
    pub fn site(&self) -> NullableLoopSite {
        self.site
    }
    /// The two genuine normal predecessor rows and four independently sealed exit rows.
    pub fn actions(&self) -> (&[(UnitDropPoint, Action); 2], &[(UnitDropPoint, Action); 4]) {
        (&self.normal, &self.carried_exit)
    }
    /// True-arm overwrite source point; not a dynamic-generation identity.
    pub fn overwrite_site(&self) -> (UnitExpressionId, UnitExpressionId, UnitDropFact) {
        self.overwrite
    }
}

pub(in crate::ownership_checking::compilation_unit) fn select_unique(
    inputs: &[SourceUnitInput<'_>],
    names: &crate::name_resolution::CompilationUnitNames,
    typed: &CompilationUnitTypes,
) -> Option<Request> {
    let mut by_source = std::collections::HashMap::with_capacity(inputs.len());
    for source in inputs {
        if by_source
            .insert(source.source_id(), source.parsed())
            .is_some()
        {
            return None;
        }
    }
    let name_index = select::NameIndex::default();
    let mut candidates = names
        .index()
        .declarations()
        .iter()
        .filter_map(|declaration| {
            select::select(&by_source, names, typed, declaration.id(), &name_index)
        });
    let site = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    Some(Request {
        site,
        result: RefCell::new(None),
    })
}

impl Request {
    pub(in crate::ownership_checking::compilation_unit) fn seal(
        self,
        owned: &crate::ownership_checking::CompilationUnitOwnership,
        typed: &CompilationUnitTypes,
    ) -> Option<SealedNullableLoop> {
        let site = self.site;
        if !owned.has_valid_ownership_model()
            || !owned.matches_raw_types(typed)
            || crate::ownership_checking::UnitLoweringFacts::requires_named_owned_body(
                owned, site.item,
            )
        {
            return None;
        }
        let ready = self.result.into_inner()?;
        // Narrow storage contract: no generic Mono closure inference. The only
        // actual transferred field is an owned, loan-free builtin List<Int>.
        {
            let mut captures = owned.captures_of(site.formation);
            let Some(capture) = captures.next() else {
                return None;
            };
            let list_of_int = matches!(typed.types().get(capture.ty()),
        Some(UnitTypeKind::Intrinsic {
            constructor: crate::type_checking::IntrinsicTypeConstructor::List,
            arguments,
        }) if matches!(arguments.as_slice(), [element]
            if typed.types().get(*element) == Some(&UnitTypeKind::Builtin(BuiltinType::Int))));
            if !list_of_int
                || captures.next().is_some()
                || capture.mode() != ClosureCaptureMode::Owned
                || capture.effect() != ClosureCaptureEffect::Move
                || capture.borrow_kind().is_some()
            {
                return None;
            }
        }
        let product = owned;
        let Some(point) = typed.call(site.call) else {
            return None;
        };
        let Some(plan) = product.iteration(site.provider) else {
            return None;
        };
        if point.target() != UnitCallTarget::FunctionValue
            || point.aborts()
            || !point.arguments().is_empty()
            || point.borrow_return().is_some()
            || plan.descriptor().binding()
                != &crate::type_checking::UnitSequentialIterationBinding::Name(site.element)
            || product.call_may_dispatch(site.call) != Some(true)
        {
            return None;
        }
        if ready.site.provider != site.provider
            || ready.site.saved != site.saved
            || !ready.commits.into_iter().all(|x| x)
            || !product.call_site_was_entered(site.call)
            || !product
                .non_null_assertion(site.take)
                .is_some_and(|assertion| {
                    assertion.non_null_transfer() == NonNullAssertionTransferKind::Consume
                        && assertion
                            .source_place()
                            .is_some_and(|place| place.is_root() && place.root() == site.saved)
                })
        {
            return None;
        }
        let mut old_cleanup = product
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(site.old));
        let old_drop = old_cleanup.next()?;
        if old_drop.point() != UnitDropPoint::CallReturn(site.call)
            || old_drop.is_conditional_temporary()
            || old_cleanup.next().is_some()
        {
            return None;
        }
        Some(SealedNullableLoop {
            site,
            normal: ready.cleanup,
            carried_exit: ready.carried_exit.resolve(site.provider)?,
            overwrite: (
                ready.overwrite.write,
                ready.overwrite.rhs,
                ready.overwrite.seed,
            ),
        })
    }
}
