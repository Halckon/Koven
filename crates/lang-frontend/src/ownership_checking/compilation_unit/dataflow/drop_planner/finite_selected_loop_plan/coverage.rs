//! Tagged exhaustion validation for a single private candidate; never a flat
//! Unit product. The ordinary template and common fallthrough are unchanged.
use super::*;
use crate::{
    ownership_checking::{
        OwnershipBindingKind, UnitIterationExitKind as Exit, UnitIterationOwnershipPlan,
        UnitIterationSourceAccess, UnitLoanTarget,
    },
    type_checking::{
        IterationProvider, ParameterMode, SequentialContainerKind, UnitSequentialIterationBinding,
    },
};

#[derive(Clone, Debug)]
pub(in super::super::super) struct FiniteCoverage {
    // Keep the actual pre-traversal template (with no flat exhaustion list)
    // separate from the observed common and independently authorized exits.
    template: UnitIterationOwnershipPlan,
    common: [LocatedAction; 2],
    zero: [LocatedAction; 5],
    current: [[LocatedAction; 6]; 2],
}

impl FiniteCoverage {
    pub(in super::super::super) fn validate(
        sealed: &Plan,
        template: &UnitIterationOwnershipPlan,
        observed: &UnitIterationOwnershipPlan,
        expected: &[(UnitStatementId, Exit, UnitDropPoint)],
    ) -> Option<Self> {
        let site = sealed.site;
        let provider = site.provider;
        let descriptor = template.descriptor();
        let [binding] = template.bindings() else {
            return None;
        };
        let backedge = sealed.backedge.point(site);
        let kind = sealed.backedge.kind();
        let exhausted = UnitDropPoint::LoopExit(provider);
        let continued = UnitDropPoint::CallReturn(site.terminal);
        if descriptor.statement() != provider
            || descriptor.source().source_unit() != site.function.source_unit()
            || descriptor.provider() != IterationProvider::Sequential(SequentialContainerKind::List)
            || descriptor.delivery() != ParameterMode::Borrow
            || descriptor.binding() != &UnitSequentialIterationBinding::Name(site.element)
            || template.source_access() != UnitIterationSourceAccess::Shared
            || !matches!(template.source(), Some(UnitLoanTarget::Place(place))
                if place.is_root() && place.root() == site.provider_source)
            || binding.symbol() != site.element
            || binding.kind() != OwnershipBindingKind::Shared
            || !template.exits().is_empty()
            || observed.descriptor() != descriptor
            || observed.source_access() != template.source_access()
            || observed.source_kind() != template.source_kind()
            || observed.bindings() != template.bindings()
            || expected
                != [
                    (provider, kind, backedge),
                    (provider, Exit::Exhaustion, exhausted),
                ]
        {
            return None;
        }
        let [common, ordinary_empty] = observed.exits() else {
            return None;
        };
        if common.kind() != kind || common.point() != backedge
            || !common.actions().iter().eq(sealed.normal.iter().map(|(point, action)| {
                debug_assert_eq!(*point, backedge);
                action
            }))
            || ordinary_empty.kind() != Exit::Exhaustion
            || ordinary_empty.point() != exhausted
            // Cross-check the authentic ordinary empty-path prefix; it is not
            // authority for either current-headed path.
            || !ordinary_empty.actions().iter().eq(sealed.zero[..4].iter().map(|(_, action)| action))
        {
            return None;
        }
        let cover = Self {
            template: template.clone(),
            common: sealed.normal.clone(),
            zero: sealed.zero.clone(),
            current: sealed.selected.clone(),
        };
        [Role::ZeroThin, Role::CurrentX, Role::CurrentY]
            .into_iter()
            .all(|role| Self::audit_lane(site, role, cover.exit(role), exhausted, continued))
            .then_some(cover)
    }

    fn audit_lane(
        site: Site,
        role: Role,
        rows: &[LocatedAction],
        exhausted: UnitDropPoint,
        returned: UnitDropPoint,
    ) -> bool {
        let [finish, source, rest @ ..] = rows else {
            return false;
        };
        if *finish != (exhausted, Action::FinishProvider(site.provider))
            || *source != (exhausted, Action::EndSource(site.provider))
        {
            return false;
        }
        let expected_drop = |row: &LocatedAction, point, symbol, origin| {
            matches!(row, (at, Action::Drop(drop)) if *at == point
                && site.drop_matches(*drop, point, symbol, origin))
        };
        match (role, rest) {
            (Role::ZeroThin, [y, x, thin]) => {
                expected_drop(y, exhausted, site.roots[1], site.root_origins[1])
                    && expected_drop(x, exhausted, site.roots[0], site.root_origins[0])
                    && expected_drop(thin, returned, site.holder, site.prior_origin)
            }
            (Role::CurrentX | Role::CurrentY, [unselected, end, holder, selected]) => {
                let side = usize::from(role == Role::CurrentY);
                let flip = 1 - side;
                expected_drop(
                    unselected,
                    exhausted,
                    site.roots[flip],
                    site.root_origins[flip],
                ) && *end
                    == (
                        returned,
                        Action::EndCaptureLoan {
                            closure: site.captures[side].lambda(),
                            source: site.captures[side].source(),
                        },
                    )
                    && expected_drop(holder, returned, site.holder, site.assignment_origin)
                    && expected_drop(
                        selected,
                        returned,
                        site.roots[side],
                        site.root_origins[side],
                    )
            }
            _ => false,
        }
    }

    pub(super) fn template(&self) -> &UnitIterationOwnershipPlan {
        &self.template
    }
    pub(super) fn common(&self) -> &[LocatedAction] {
        &self.common
    }

    pub(super) fn exit(&self, role: Role) -> &[LocatedAction] {
        match role {
            Role::ZeroThin => &self.zero,
            Role::CurrentX => &self.current[0],
            Role::CurrentY => &self.current[1],
        }
    }

    #[cfg(test)]
    pub(super) fn denies_missing_swapped_duplicate(&self, sealed: &Plan) -> bool {
        let site = sealed.site;
        let ex = UnitDropPoint::LoopExit(site.provider);
        let returned = UnitDropPoint::CallReturn(site.terminal);
        let mut duplicate = self.current[0].clone();
        duplicate[5] = duplicate[4].clone();
        !Self::audit_lane(site, Role::CurrentX, &self.current[1], ex, returned)
            && !Self::audit_lane(site, Role::CurrentX, &self.current[0][..5], ex, returned)
            && !Self::audit_lane(site, Role::CurrentX, &duplicate, ex, returned)
            && !Self::audit_lane(site, Role::ZeroThin, &self.current[0], ex, returned)
    }
}
