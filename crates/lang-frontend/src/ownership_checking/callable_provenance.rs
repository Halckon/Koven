//! Read-only callable source facts share the existing sealed ownership analysis identity.

pub(super) mod graph;
mod graph_kernel;
#[cfg(kani)]
mod graph_kernel_kani;
#[cfg(test)]
mod graph_kernel_tests;

use std::collections::{BTreeMap, BTreeSet};

use super::{CompilationUnitOwnership, OwnershipCheckedFile};
use crate::{
    ast::ExpressionId,
    name_resolution::{SymbolId, UnitSymbolId},
    source::Span,
    type_checking::{TypeId, UnitCallableTarget, UnitExpressionId, UnitTypeId},
};

/// A proved source identity; this fact does not transfer ownership or prove a loan alive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallableOrigin {
    /// The concrete lambda AST origin, independent of its runtime capture values.
    Lambda(ExpressionId),
    /// A real Function parameter in this callable's entry state.
    Parameter(SymbolId),
    /// A uniquely selected, non-deferred ordinary source function.
    KnownFunction(SymbolId),
    /// A committed source call whose completed callee has a pointer return summary.
    FactoryResult(ExpressionId),
}

/// Source-qualified counterpart of a single-file callable source identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitCallableOrigin {
    /// The concrete lambda AST origin qualified by source unit.
    Lambda(UnitExpressionId),
    /// A real Function parameter in this callable's entry state.
    Parameter(UnitSymbolId),
    /// A uniquely selected ordinary top-level source declaration.
    KnownFunction(UnitCallableTarget),
    /// A committed source call whose completed callee has a pointer return summary.
    FactoryResult(UnitExpressionId),
}

/// An empty-environment return with stable source identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerCallableReturnOrigin {
    /// The normally returned lambda has no captures.
    Lambda(ExpressionId),
    /// The normally returned callable is a selected ordinary source function.
    KnownFunction(SymbolId),
}

/// An empty-environment return with stable, source-qualified identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitPointerCallableReturnOrigin {
    /// The normally returned lambda has no captures.
    Lambda(UnitExpressionId),
    /// The normally returned callable is a selected ordinary source declaration.
    KnownFunction(UnitCallableTarget),
}

macro_rules! origin_fact {
    ($(#[$constructor:meta])* $fact:ident, $expression:ty, $origin:ty) => {
        /// Callable provenance for one normally completed expression.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $fact {
            expression: $expression,
            origin: $origin,
            span: Span,
        }
        impl $fact {
            $(#[$constructor])*
            pub(super) const fn new(expression: $expression, origin: $origin, span: Span) -> Self {
                Self {
                    expression,
                    origin,
                    span,
                }
            }
            /// The expression whose runtime callable has this source.
            #[must_use]
            pub const fn expression(self) -> $expression {
                self.expression
            }
            /// The proved source; environment runtime values are not part of identity.
            #[must_use]
            pub const fn origin(self) -> $origin {
                self.origin
            }
            /// The actual use expression location.
            #[must_use]
            pub const fn span(self) -> Span {
                self.span
            }
        }
    };
}
origin_fact!(
    #[cfg(test)]
    CallableOriginFact,
    ExpressionId,
    CallableOrigin
);
origin_fact!(UnitCallableOriginFact, UnitExpressionId, UnitCallableOrigin);

macro_rules! return_summary {
    ($(#[$constructor:meta])* $summary:ident, $target:ty, $expression:ty, $origin:ty, $ty:ty) => {
        /// One normal pointer return from a completed source function body.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $summary {
            target: $target,
            return_value: $expression,
            origin: $origin,
            function_type: $ty,
            span: Span,
        }
        impl $summary {
            $(#[$constructor])*
            pub(super) const fn new(
                target: $target,
                return_value: $expression,
                origin: $origin,
                function_type: $ty,
                span: Span,
            ) -> Self {
                Self {
                    target,
                    return_value,
                    origin,
                    function_type,
                    span,
                }
            }
            /// The factory source function, rather than its returned callable.
            #[must_use]
            pub const fn target(self) -> $target {
                self.target
            }
            /// The actual normally delivered return operand, preserving Group nodes.
            #[must_use]
            pub const fn return_value(self) -> $expression {
                self.return_value
            }
            /// The returned callable source after transparent grouping.
            #[must_use]
            pub const fn origin(self) -> $origin {
                self.origin
            }
            /// Declaration return identity; generic callsites use their instantiated call facts.
            #[must_use]
            pub const fn function_type(self) -> $ty {
                self.function_type
            }
            /// The normal return operand location.
            #[must_use]
            pub const fn span(self) -> Span {
                self.span
            }
        }
    };
}
return_summary!(
    #[cfg(test)]
    PointerCallableReturnSummary,
    SymbolId,
    ExpressionId,
    PointerCallableReturnOrigin,
    TypeId
);
return_summary!(
    UnitPointerCallableReturnSummary,
    UnitCallableTarget,
    UnitExpressionId,
    UnitPointerCallableReturnOrigin,
    UnitTypeId
);
// SPEC-0365: the single normally returned capturing (move) lambda of a source factory. Its
// environment travels in the returned closure value; `origin` is the lambda expression, or the
// call whose returned closure this factory delivers unchanged (SPEC-1567).
return_summary!(
    UnitClosureCallableReturnSummary,
    UnitCallableTarget,
    UnitExpressionId,
    UnitExpressionId,
    UnitTypeId
);

#[derive(Clone, Debug, Default)]
pub(super) struct FileCallableFacts {
    pub(super) origins: Vec<CallableOriginFact>,
    pub(super) returns: Vec<PointerCallableReturnSummary>,
}

/// A source-qualified interpolation operand reached by ownership analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitInterpolationEvaluation {
    pub(super) operand: UnitExpressionId,
    pub(super) requirement: Option<UnitCallableTarget>,
    pub(super) completes: bool,
}

impl UnitInterpolationEvaluation {
    /// The source operand that was evaluated.
    pub const fn operand(self) -> UnitExpressionId {
        self.operand
    }
    /// Whether the evaluated operand has a normal continuation.
    pub const fn completes(self) -> bool {
        self.completes
    }
    /// The implicit protocol call on a normal continuation.
    pub const fn requirement(self) -> Option<UnitCallableTarget> {
        self.requirement
    }
}

pub(super) type InterpolationEvaluations = BTreeMap<UnitExpressionId, UnitInterpolationEvaluation>;

pub(super) fn merge_interpolation_evaluations(
    accumulated: &mut InterpolationEvaluations,
    incoming: impl IntoIterator<Item = UnitInterpolationEvaluation>,
) {
    for entry in incoming {
        accumulated
            .entry(entry.operand)
            .and_modify(|previous| {
                previous.completes |= entry.completes;
            })
            .or_insert(entry);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct UnitCallableFacts {
    pub(super) call_dispatch: BTreeMap<UnitExpressionId, bool>,
    pub(super) completed_arguments: BTreeSet<UnitExpressionId>,
    pub(super) entered_calls: BTreeSet<UnitExpressionId>,
    pub(super) interpolation_evaluations: Vec<UnitInterpolationEvaluation>,
    pub(super) entered_lambdas: BTreeSet<UnitExpressionId>,
    pub(super) origins: Vec<UnitCallableOriginFact>,
    pub(super) returns: Vec<UnitPointerCallableReturnSummary>,
    pub(super) closure_returns: Vec<UnitClosureCallableReturnSummary>,
}

impl OwnershipCheckedFile {
    /// Deterministic callable facts from this successful analysis; unavailable sources are absent.
    #[must_use]
    pub fn callable_origins(&self) -> &[CallableOriginFact] {
        &self.callable_provenance.origins
    }
    /// No source is guessed from a Function signature or a deferred name expression.
    #[must_use]
    pub fn callable_origin(&self, expression: ExpressionId) -> Option<CallableOriginFact> {
        self.callable_origins()
            .iter()
            .copied()
            .find(|fact| fact.expression == expression)
    }
    /// Empty-environment return summaries belonging to this same typed/ownership chain.
    #[must_use]
    pub fn pointer_callable_returns(&self) -> &[PointerCallableReturnSummary] {
        &self.callable_provenance.returns
    }
    /// Multiple normal returns, capturing environments and unknown sources have no summary.
    #[must_use]
    pub fn pointer_callable_return(
        &self,
        target: SymbolId,
    ) -> Option<&PointerCallableReturnSummary> {
        self.pointer_callable_returns()
            .iter()
            .find(|summary| summary.target == target)
    }
}

impl CompilationUnitOwnership {
    /// Whether any analyzed path completes the call's operands and can enter its callee.
    /// Unvisited sites have no fact. Calls returning Nothing can still enter their callee.
    #[must_use]
    pub fn call_may_dispatch(&self, call: UnitExpressionId) -> Option<bool> {
        self.callable_provenance.call_dispatch.get(&call).copied()
    }

    /// Reports whether evaluating the source call argument produced a normal value.
    #[must_use]
    pub fn call_argument_completed(&self, expression: UnitExpressionId) -> bool {
        self.callable_provenance
            .completed_arguments
            .contains(&expression)
    }

    /// Reports whether this validated analysis entered evaluation of the call.
    /// A call can be entered even if evaluating its receiver or an argument exits early.
    #[must_use]
    pub fn call_site_was_entered(&self, expression: UnitExpressionId) -> bool {
        self.callable_provenance.entered_calls.contains(&expression)
    }

    /// The interpolation evaluation frontier, sorted by source-qualified operand.
    #[must_use]
    pub fn interpolation_evaluations(&self) -> &[UnitInterpolationEvaluation] {
        &self.callable_provenance.interpolation_evaluations
    }

    /// Reports whether ownership reached the lambda formation and checked its body.
    #[must_use]
    pub fn lambda_was_entered(&self, expression: UnitExpressionId) -> bool {
        self.callable_provenance
            .entered_lambdas
            .contains(&expression)
    }

    /// Deterministic, source-qualified callable facts from this successful analysis.
    #[must_use]
    pub fn callable_origins(&self) -> &[UnitCallableOriginFact] {
        &self.callable_provenance.origins
    }
    /// Returns the proved source at this use; type shape alone never defines an environment.
    #[must_use]
    pub fn callable_origin(&self, expression: UnitExpressionId) -> Option<UnitCallableOriginFact> {
        self.callable_origins()
            .iter()
            .copied()
            .find(|fact| fact.expression == expression)
    }
    /// Empty-environment source return summaries; callsite substitution remains a typed fact.
    #[must_use]
    pub fn pointer_callable_returns(&self) -> &[UnitPointerCallableReturnSummary] {
        &self.callable_provenance.returns
    }
    /// Returns a summary only for a completed source factory with one proved normal delivery.
    #[must_use]
    pub fn pointer_callable_return(
        &self,
        target: UnitCallableTarget,
    ) -> Option<&UnitPointerCallableReturnSummary> {
        self.pointer_callable_returns()
            .iter()
            .find(|summary| summary.target == target)
    }
    /// SPEC-0365: factories whose one normal return is a capturing (move) lambda.
    #[must_use]
    pub fn closure_callable_returns(&self) -> &[UnitClosureCallableReturnSummary] {
        &self.callable_provenance.closure_returns
    }
    /// The capturing-lambda return of a completed source factory with one proved delivery;
    /// disjoint from [`Self::pointer_callable_return`].
    #[must_use]
    pub fn closure_callable_return(
        &self,
        target: UnitCallableTarget,
    ) -> Option<&UnitClosureCallableReturnSummary> {
        self.closure_callable_returns()
            .iter()
            .find(|summary| summary.target == target)
    }
}
