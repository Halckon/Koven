//! One non-replaying, scope-owned finite checklist for the real Checker visits.
use super::super::super::super::{ActiveLoanOwner, ActiveLoanTarget, Flows, State};
use super::super::recognize::Completion;
use super::*;
use crate::name_resolution::DeclarationId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super::super::super) enum Stage {
    Entry,
    TrueArm,
    FalseArm,
    Completed,
    BeforeTerminal,
    AfterTerminal,
    Ready,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super::super::super) enum Rejection {
    OutOfOrder(Stage),
    NonNormal(Stage),
    OwnedRoots(Stage),
    Provider(Stage),
    Holder(Stage),
    Captures(Stage),
    Incomplete(Stage),
    MissingOrConflictingObstruction,
}

pub(in super::super::super::super) struct Ready {
    pub(in super::super::super::super) armed: ArmedSite,
    pub(in super::super::super::super) owner: Arc<()>,
    pub(in super::super::super::super) obstruction: Span,
}

pub(in super::super::super::super) struct Collector {
    armed: ArmedSite,
    completion: Completion,
    owner: Arc<()>,
    next: Stage,
    failed: Option<Rejection>,
    obstruction: Option<Span>,
}

impl Collector {
    pub(in super::super::super::super) fn begin(
        checker: &Checker<'_>,
        declaration: DeclarationId,
        item: UnitItemId,
    ) -> Result<Self, super::super::recognize::ShapeRejection> {
        Self::begin_mode(checker, declaration, item, Completion::Fallthrough)
    }

    pub(in super::super::super::super) fn begin_break(
        checker: &Checker<'_>,
        declaration: DeclarationId,
        item: UnitItemId,
        jump: crate::ast::ExpressionId,
    ) -> Result<Self, super::super::recognize::ShapeRejection> {
        Self::begin_mode(checker, declaration, item, Completion::Break(jump))
    }

    pub(in super::super::super::super) fn begin_continue(
        checker: &Checker<'_>,
        declaration: DeclarationId,
        item: UnitItemId,
        jump: crate::ast::ExpressionId,
    ) -> Result<Self, super::super::recognize::ShapeRejection> {
        Self::begin_mode(checker, declaration, item, Completion::Continue(jump))
    }

    fn begin_mode(
        checker: &Checker<'_>,
        declaration: DeclarationId,
        item: UnitItemId,
        completion: Completion,
    ) -> Result<Self, super::super::recognize::ShapeRejection> {
        let (site, tail) =
            super::super::recognize::recognize(checker, declaration, item, completion)?;
        Ok(Self {
            armed: ArmedSite {
                site,
                tail,
                continue_jump: match completion {
                    Completion::Continue(jump) => Some(jump),
                    _ => None,
                },
                jump: match completion {
                    Completion::Break(id) => Some(id),
                    _ => None,
                },
            },
            completion,
            owner: checker.typed.analysis_owner().clone(),
            next: Stage::Entry,
            failed: None,
            obstruction: None,
        })
    }

    pub(in super::super::super::super) fn provider(&self, provider: UnitStatementId) -> bool {
        self.armed.site.provider == provider
    }

    pub(in super::super::super::super) fn split(&self, split: UnitExpressionId) -> bool {
        self.armed.site.rhs == split
    }

    pub(in super::super::super::super) fn terminal(&self, call: UnitExpressionId) -> bool {
        self.armed.site.terminal == call
    }

    pub(in super::super::super::super) fn flow(&mut self, stage: Stage, flows: &Flows) {
        let state = flows
            .next
            .as_ref()
            .filter(|_| flows.breaks.is_none() && flows.continues.is_none());
        let state = match (self.completion, stage) {
            (Completion::Break(_), Stage::Completed) => flows
                .breaks
                .as_deref()
                .filter(|_| flows.next.is_none() && flows.continues.is_none()),
            (Completion::Continue(_), Stage::Completed) => flows
                .continues
                .as_deref()
                .filter(|_| flows.next.is_none() && flows.breaks.is_none()),
            _ => state,
        };
        if let Some(state) = state {
            self.state(stage, state);
        } else if self.failed.is_none() {
            self.failed = Some(Rejection::NonNormal(stage));
        }
    }

    pub(in super::super::super::super) fn state(&mut self, stage: Stage, state: &State) {
        if self.failed.is_some() {
            return;
        }
        if self.next != stage {
            self.failed = Some(Rejection::OutOfOrder(stage));
            return;
        }
        let site = self.armed.site;
        if site
            .roots
            .iter()
            .any(|root| state.moved.contains_key(root) || state.non_owning.contains_key(root))
        {
            self.failed = Some(Rejection::OwnedRoots(stage));
            return;
        }
        let provider = state.loans.iter().filter(|loan|
            loan.owner == ActiveLoanOwner::IterationSource(site.provider)
                && loan.kind == LoanKind::Shared && !loan.reserved
                && matches!(&loan.target, ActiveLoanTarget::Place(p) if p.is_root() && p.root() == site.provider_source)
        ).count();
        let during = matches!(
            stage,
            Stage::Entry | Stage::TrueArm | Stage::FalseArm | Stage::Completed
        );
        if provider != usize::from(during) {
            self.failed = Some(Rejection::Provider(stage));
            return;
        }
        let mut captures = [0; 2];
        for loan in &state.loans {
            let ActiveLoanTarget::Place(place) = &loan.target else {
                continue;
            };
            let Some(role) = site.roots.iter().position(|root| *root == place.root()) else {
                continue;
            };
            // Relevant root references are exactly the selected Shared closure
            // captures. No independently live competing loan is authority.
            if !place.is_root()
                || loan.owner != ActiveLoanOwner::Closure(site.captures[role].lambda())
                || loan.kind != LoanKind::Shared
                || loan.reserved
            {
                self.failed = Some(Rejection::Captures(stage));
                return;
            }
            captures[role] += 1;
        }
        let expected = match stage {
            Stage::Entry | Stage::AfterTerminal => [0, 0],
            Stage::TrueArm => [1, 0],
            Stage::FalseArm => [0, 1],
            Stage::Completed | Stage::BeforeTerminal => [1, 1],
            Stage::Ready => {
                self.failed = Some(Rejection::OutOfOrder(stage));
                return;
            }
        };
        if captures != expected {
            self.failed = Some(Rejection::Captures(stage));
            return;
        }
        if stage == Stage::Entry
            && state
                .closures
                .get(&site.holder)
                .is_none_or(|values| values.len() != 1 || !values.contains(&site.initial))
            || stage == Stage::Completed
                && state.closures.get(&site.holder).is_none_or(|values| {
                    values.len() != 2
                        || !site
                            .captures
                            .iter()
                            .all(|cap| values.contains(&cap.lambda()))
                })
        {
            self.failed = Some(Rejection::Holder(stage));
            return;
        }
        self.next = match stage {
            Stage::Entry => Stage::TrueArm,
            Stage::TrueArm => Stage::FalseArm,
            Stage::FalseArm => Stage::Completed,
            Stage::Completed => Stage::BeforeTerminal,
            Stage::BeforeTerminal => Stage::AfterTerminal,
            Stage::AfterTerminal => Stage::Ready,
            Stage::Ready => unreachable!("rejected earlier"),
        };
    }

    // Called only by the exact unsupported transport emitter. Merely seeing
    // an equal diagnostic code/span elsewhere does not create authority.
    pub(in super::super::super::super) fn obstructed(
        &mut self,
        loop_id: UnitStatementId,
        body: UnitStatementId,
        origin: Span,
    ) {
        let site = self.armed.site;
        if site.provider != loop_id {
            return;
        }
        if self.next != Stage::BeforeTerminal
            || site.body != body
            || !site.captures.iter().any(|c| c.reference_span() == origin)
            || self.obstruction.replace(origin).is_some()
        {
            self.failed = Some(Rejection::MissingOrConflictingObstruction);
        }
    }

    pub(in super::super::super::super) fn finish(self) -> Result<Ready, Rejection> {
        Ok(Ready {
            obstruction: self.verify_completed()?,
            armed: self.armed,
            owner: self.owner,
        })
    }

    fn verify_completed(&self) -> Result<Span, Rejection> {
        if let Some(failed) = &self.failed {
            return Err(failed.clone());
        }
        if self.next != Stage::Ready {
            return Err(Rejection::Incomplete(self.next));
        }
        self.obstruction
            .ok_or(Rejection::MissingOrConflictingObstruction)
    }
}
