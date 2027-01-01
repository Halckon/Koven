//! Nondefault test-only evidence from the actual Project object transaction.
//! No production CLI surface, alternate lowering entry, or route decision.
mod p003_compile_only;
pub use p003_compile_only::{PollCompileReceipt, verify_original_poll};

use crate::{
    llvm::entry::NativeEntryPlan,
    ssa::model::{Function, FunctionId, Operation, Origin, Program},
};
use lang_frontend::{
    name_resolution::{
        DeclarationId, SourceUnitId, SourceUnitInput, ValidatedCompilationUnitNames,
    },
    parser::Expression,
    source::{SourceId, SourceMap, Span},
    type_checking::{UnitCallableTarget, UnitExpressionId, UnitItemId, UnitTypeId},
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
};

/// Physical SSA identity, local to the single observed verified Program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FunctionIdentity {
    /// Actual module ordinal.
    pub module: usize,
    /// Actual function ordinal.
    pub function: usize,
}

fn identity(id: FunctionId) -> FunctionIdentity {
    FunctionIdentity {
        module: id.module().index(),
        function: id.index(),
    }
}

/// Completed route. An absent or unproven event is never a successful route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectRoute {
    /// An actual successful Refine emitter.
    Refine,
    /// Existing ordinary compatibility path.
    Compatibility,
    /// Existing legacy path without a Refine entry.
    LegacyNoRefineEntry,
    /// No authenticated route completion in this observation.
    Unclassified,
}

/// Actual source role, separate from classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectSourceRole {
    /// Ordinary planned callable.
    Ordinary,
    /// Refine owned-nested emitter.
    OwnedNested,
    /// Refine scoped worker.
    ScopedWorker,
    /// Planned nominal deinitializer.
    Deinit,
    /// Verified planned generated thunk.
    PlannedThunk,
    /// Verified direct borrowed generated worker.
    DirectBorrowedWorker,
    /// Verified direct borrowed initializer.
    DirectBorrowedInitializer,
    /// Verified direct borrowed thunk.
    DirectBorrowedThunk,
}

impl ProjectSourceRole {
    fn generated(self) -> bool {
        matches!(
            self,
            Self::PlannedThunk
                | Self::DirectBorrowedWorker
                | Self::DirectBorrowedInitializer
                | Self::DirectBorrowedThunk
        )
    }
}

/// Source/instance coordinates from the actual authenticated lowering plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceEvidence {
    /// Actual unit identity.
    pub source_unit: SourceUnitId,
    /// Actual unwrapped item lowered.
    pub source_item: UnitItemId,
    /// Actual planned authored root.
    pub owner_root: UnitItemId,
    /// Exact authored owner item span.
    pub owner_span: Span,
    /// Actual plan-local source token ordinal.
    pub source_token: usize,
    /// Actual resolved source callable/nominal target.
    pub callable: UnitCallableTarget,
    /// Concrete type argument identities in this analysis.
    pub type_arguments: Vec<UnitTypeId>,
    /// Specialized Self identity, if present.
    pub static_self: Option<UnitTypeId>,
    /// Ordered argument slot and actual plan-local callable token.
    pub callable_arguments: Vec<(usize, usize)>,
    /// Source location of the actual lowered body.
    pub lowering_span: Span,
    /// Actual lowering lambda, if this body is a lambda.
    pub lambda: Option<(UnitExpressionId, Span)>,
    /// Actual emitter/source role.
    pub role: ProjectSourceRole,
}

/// An actual source input from the same Unit's source registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceReceipt {
    /// Actual SourceMap identity.
    pub source_id: SourceId,
    /// Actual compilation-unit identity.
    pub source_unit: SourceUnitId,
    /// Host-issued source root identity (None for memory document).
    pub root_identity: Option<String>,
    /// Host-issued logical path.
    pub logical_path: Option<String>,
    /// Exact source text consumed by the compiler.
    pub text: String,
}

/// Incoming verified SSA operand linking a final function to a concrete use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum IncomingRole {
    /// Closure construction's thunk.
    ClosureThunk,
    /// Address of a function.
    FunctionAddress,
    /// Container initializer.
    ContainerInitializer,
    /// Direct call.
    DirectCall,
    /// Borrow call.
    BorrowCall,
    /// Range call.
    RangeCall,
}

/// Exact caller and instruction identity from the actual verified Program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingEvidence {
    /// Actual caller identity.
    pub caller: FunctionIdentity,
    /// Actual caller-local instruction ordinal.
    pub instruction: usize,
    /// Actual caller-local block ordinal.
    pub block: usize,
    /// Instruction source anchor.
    pub origin: Span,
    /// Actual typed target operand role.
    pub role: IncomingRole,
}

/// One row for every final SSA function emitted in this native object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FunctionReceipt {
    /// Physical function identity.
    pub id: FunctionIdentity,
    /// Emitted name, descriptive only; never used to infer a route.
    pub name: String,
    /// Exact final source span or synthetic anchor.
    pub origin: Span,
    /// Distinguish a synthetic anchor from a genuine authored Origin.
    pub synthetic_origin: bool,
    /// Route from actual completion event, or explicit unclassified.
    pub route: ProjectRoute,
    /// Authenticated source/instance coordinates when available.
    pub source: Option<SourceEvidence>,
    /// Actual verified incoming operand associations (not route evidence alone).
    pub incoming: Vec<IncomingEvidence>,
}

/// Published object receipt for one actual Project emission invocation.
#[derive(Debug, PartialEq, Eq)]
pub struct ProjectObjectReceipt {
    /// Actual successfully published output path.
    pub object_path: PathBuf,
    /// Exact bytes produced by LLVM's actual object buffer and written to the sibling.
    pub object_bytes: Vec<u8>,
    /// Function selected by the actual NativeEntryPlan.
    pub entry: FunctionIdentity,
    /// Source declaration selected before native process planning.
    pub entry_declaration: DeclarationId,
    /// Complete final verified SSA function inventory.
    pub functions: Vec<FunctionReceipt>,
    /// Complete actual input/source-unit registry.
    pub sources: Vec<SourceReceipt>,
}

struct Completion {
    origin: Origin,
    name: String,
    route: ProjectRoute,
    role: Option<ProjectSourceRole>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Attempted,
    Started,
    Staged,
    Published,
}

struct Scope {
    phase: Phase,
    object: Option<PathBuf>,
    source_registry: Option<(DeclarationId, Vec<SourceReceipt>)>,
    lambdas: HashMap<Span, usize>,
    planned: BTreeMap<FunctionId, SourceEvidence>,
    completed: BTreeMap<FunctionId, Completion>,
    staged: Option<(PathBuf, ProjectObjectReceipt)>,
    published: Option<ProjectObjectReceipt>,
    invalid: bool,
}

impl Scope {
    fn advance(&mut self, expected: Phase, next: Phase) -> bool {
        if self.invalid || self.phase != expected {
            self.invalid = true;
            return false;
        }
        self.phase = next;
        true
    }

    fn cleanly_published(&self) -> bool {
        !self.invalid
            && self.phase == Phase::Published
            && self.published.is_some()
            && self.staged.is_none()
            && self.source_registry.is_none()
            && self.planned.is_empty()
            && self.completed.is_empty()
    }
}

thread_local! {
    static ACTIVE: RefCell<Option<Scope>> = const { RefCell::new(None) };
}

/// Observe one invocation of the existing actual emitter. The receipt is None
/// on an emitter error, incomplete or ambiguous observation. Unwinding always clears scope.
/// This function cannot choose a route, rerun lowering, or publish an object.
pub fn observe_project_object<T, E>(
    object: &Path,
    emit: impl FnOnce() -> Result<T, E>,
) -> (Result<T, E>, Option<ProjectObjectReceipt>) {
    let (result, scope) = capture_scope(Some(object.to_owned()), emit);
    let receipt = if result.is_ok() && scope.cleanly_published() {
        scope.published
    } else {
        None
    };
    (result, receipt)
}

// Private scoped observation shared by the existing actual object transaction
// and the feature-only non-publishing P0-03 compile check.
fn capture_scope<T>(object: Option<PathBuf>, observe: impl FnOnce() -> T) -> (T, Scope) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(active) = slot.as_mut() {
            // Even when the inner panic is caught by the outer emitter, that
            // outer observation is now ambiguous and cannot publish evidence.
            active.invalid = true;
            panic!("nested Project object observation");
        }
        #[cfg(test)]
        let invalid = crate::ssa::per_family_override_active();
        #[cfg(not(test))]
        let invalid = false;
        *slot = Some(Scope {
            phase: Phase::Idle,
            object,
            source_registry: None,
            lambdas: HashMap::new(),
            planned: BTreeMap::new(),
            completed: BTreeMap::new(),
            staged: None,
            published: None,
            invalid,
        });
    });
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.with(|slot| {
                let _ = slot.take();
            });
        }
    }
    let _reset = Reset;
    let result = observe();
    let scope = ACTIVE
        .with(|slot| slot.take())
        .expect("active Project observation");
    (result, scope)
}

fn with_scope(f: impl FnOnce(&mut Scope)) {
    ACTIVE.with(|slot| {
        if let Some(scope) = slot.borrow_mut().as_mut()
            && !scope.invalid
        {
            f(scope);
        }
    });
}

pub(crate) fn active() -> bool {
    ACTIVE.with(|slot| slot.borrow().as_ref().is_some_and(|scope| !scope.invalid))
}

#[cfg(test)]
pub(crate) fn forced_path() {
    with_scope(|scope| scope.invalid = true);
}

// Each actual emitter entry marks the attempt before validating or selecting
// anything. An attempted second emission is ambiguous even if it fails before
// its source registry is available. This never changes production behavior.
pub(crate) fn attempt() {
    with_scope(|scope| {
        scope.advance(Phase::Idle, Phase::Attempted);
    });
}

// Register the *existing* actual Unit inputs only when the opt-in scope is
// active. Preserve source bytes and Unit identity; do not parse or reanalyze.
pub(crate) fn begin(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    declaration: DeclarationId,
) {
    with_scope(|scope| {
        if !scope.advance(Phase::Attempted, Phase::Started) {
            return;
        }
        let index = names.names().index();
        let mut registry = Vec::new();
        let mut by_source = HashMap::new();
        for input in inputs {
            if by_source.insert(input.source_id(), input).is_some() {
                scope.invalid = true;
                return;
            }
        }
        for unit in index.source_units() {
            let id = unit.source_id();
            // Lookup by full SourceId (including the SourceMap's private
            // identity), while preserving canonical registry iteration order.
            let Some(input) = by_source.remove(&id) else {
                scope.invalid = true;
                return;
            };
            if input.parsed().source_id() != id {
                scope.invalid = true;
                return;
            }
            let Ok(text) = sources.source_text(id) else {
                scope.invalid = true;
                return;
            };
            for (_, node) in input.parsed().ast().expressions().iter() {
                if matches!(node.payload(), Expression::Lambda { .. }) {
                    *scope.lambdas.entry(node.span()).or_default() += 1;
                }
            }
            registry.push(SourceReceipt {
                source_id: id,
                source_unit: unit.id(),
                root_identity: input.root_identity().map(str::to_owned),
                logical_path: input.logical_path().map(str::to_owned),
                text: text.to_owned(),
            });
        }
        if !by_source.is_empty()
            || registry.len() != inputs.len()
            || index
                .declarations()
                .get(declaration.index())
                .is_none_or(|row| row.id() != declaration)
        {
            scope.invalid = true;
            return;
        }
        scope.source_registry = Some((declaration, registry));
    });
}

pub(crate) fn planned(id: FunctionId, source: SourceEvidence) {
    with_scope(|scope| {
        if scope.phase != Phase::Started {
            scope.invalid = true;
            return;
        }
        if scope.planned.insert(id, source).is_some() {
            scope.invalid = true;
        }
    });
}

pub(crate) fn completed(function: &Function, route: ProjectRoute, role: Option<ProjectSourceRole>) {
    with_scope(|scope| {
        if scope.phase != Phase::Started {
            scope.invalid = true;
            return;
        }
        let event = Completion {
            name: function.name.clone(),
            origin: function.origin.clone(),
            route,
            role,
        };
        if scope.completed.insert(function.id(), event).is_some() {
            scope.invalid = true;
        }
    });
}

fn target(operation: &Operation) -> Option<(FunctionId, IncomingRole)> {
    match operation {
        Operation::ClosureConstruct { thunk, .. } => Some((*thunk, IncomingRole::ClosureThunk)),
        Operation::FunctionAddress { target } => Some((*target, IncomingRole::FunctionAddress)),
        Operation::ContainerGenerate { initializer, .. } => {
            Some((*initializer, IncomingRole::ContainerInitializer))
        }
        Operation::DirectCall { callee, .. } => Some((*callee, IncomingRole::DirectCall)),
        Operation::BorrowCall { callee, .. } => Some((*callee, IncomingRole::BorrowCall)),
        Operation::RangeCall { callee, .. } => Some((*callee, IncomingRole::RangeCall)),
        _ => None,
    }
}

// Called only after lower_verified_module and the real LLVM object write
// succeeded. The incoming operation identities come from that same verified
// Program; this observer does not rerun its verifier or any admission gate.
pub(crate) fn emitted(program: &Program, entry: NativeEntryPlan, sibling: &Path, bytes: &[u8]) {
    with_scope(|scope| {
        if !scope.advance(Phase::Started, Phase::Staged) {
            return;
        }
        let Some((declaration, sources)) = scope.source_registry.take() else {
            scope.invalid = true;
            return;
        };
        if scope.staged.is_some() || scope.published.is_some() || bytes.is_empty() {
            scope.invalid = true;
            return;
        }
        let mut incoming = BTreeMap::<FunctionId, Vec<IncomingEvidence>>::new();
        for module in &program.modules {
            for caller in &module.functions {
                // The same verified Program's actual block membership; no
                // repeated linear instruction search or verifier invocation.
                for block in &caller.blocks {
                    for &instruction in &block.instructions {
                        let Some(row) = caller.instruction(instruction) else {
                            scope.invalid = true;
                            return;
                        };
                        let Some((id, role)) = target(&row.operation) else {
                            continue;
                        };
                        if row.id.function() != caller.id()
                            || row.id != instruction
                            || row.block != block.id
                        {
                            scope.invalid = true;
                            return;
                        }
                        incoming.entry(id).or_default().push(IncomingEvidence {
                            caller: identity(caller.id()),
                            instruction: row.id.index(),
                            block: row.block.index(),
                            origin: row.origin.span(),
                            role,
                        });
                    }
                }
            }
        }
        let by_unit: BTreeMap<_, _> = sources
            .iter()
            .map(|input| (input.source_unit, input.source_id))
            .collect();
        let mut functions = Vec::new();
        let mut seen = BTreeSet::new();
        for module in &program.modules {
            for function in &module.functions {
                let id = function.id();
                if !seen.insert(id) {
                    scope.invalid = true;
                    return;
                }
                let origin = function.origin.span();
                let mut source = scope.planned.remove(&id);
                let event = scope.completed.remove(&id);
                let linked = incoming.remove(&id).unwrap_or_default();
                let source_valid = source.as_ref().is_some_and(|s| {
                    by_unit.get(&s.source_unit) == Some(&s.lowering_span.source_id())
                        && (s.role.generated()
                            || function.origin == Origin::Source(s.lowering_span))
                });
                if !source_valid {
                    source = None;
                }
                let mut route = ProjectRoute::Unclassified;
                if let Some(event) = event {
                    if event.origin != function.origin || event.name != function.name {
                        scope.invalid = true;
                        return;
                    }
                    if let Some(source) = source.as_mut() {
                        if let Some(role) = event.role {
                            source.role = role;
                        }
                        // Match the former generated census's proof boundary:
                        // actual authenticated generated emitter, exact authored
                        // lambda origin, and actual verified incoming target.
                        if !source.role.generated()
                            || (matches!(function.origin, Origin::Source(_))
                                && scope.lambdas.get(&origin) == Some(&1)
                                && !linked.is_empty())
                        {
                            route = event.route;
                        }
                    }
                }
                functions.push(FunctionReceipt {
                    id: identity(id),
                    name: function.name.clone(),
                    origin,
                    synthetic_origin: matches!(function.origin, Origin::Synthetic { .. }),
                    route,
                    source,
                    incoming: linked,
                });
            }
        }
        let entry = entry.function();
        if !scope.completed.is_empty()
            || !scope.planned.is_empty()
            || !incoming.is_empty()
            || !seen.contains(&entry)
        {
            scope.invalid = true;
            return;
        }
        let Some(object_path) = scope.object.clone() else {
            scope.invalid = true;
            return;
        };
        scope.staged = Some((
            sibling.to_owned(),
            ProjectObjectReceipt {
                object_path,
                object_bytes: bytes.to_vec(),
                entry: identity(entry),
                entry_declaration: declaration,
                functions,
                sources,
            },
        ));
    });
}

// Called only after the existing exact SiblingObject rename succeeds.
// The same path previously written by LLVM must be the one actually committed.
pub(crate) fn published(sibling: &Path, object: &Path) {
    with_scope(|scope| {
        if !scope.advance(Phase::Staged, Phase::Published) {
            return;
        }
        let Some((staged_path, receipt)) = scope.staged.take() else {
            scope.invalid = true;
            return;
        };
        if staged_path != sibling
            || scope.object.as_deref() != Some(object)
            || scope.published.is_some()
        {
            scope.invalid = true;
            return;
        }
        scope.published = Some(receipt);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observation_rejects_duplicate_attempt_and_caught_nested_scope() {
        let path = Path::new("unused-observation.o");
        // Synthetic phase states only: never forge a successful object receipt.
        for phase in [
            Phase::Attempted,
            Phase::Started,
            Phase::Staged,
            Phase::Published,
        ] {
            let (_, receipt) = observe_project_object(path, || {
                with_scope(|scope| {
                    scope.phase = phase;
                    assert!(scope.source_registry.is_none());
                    assert!(scope.published.is_none());
                });
                attempt();
                assert!(!active(), "second emitter attempt after {phase:?}");
                Ok::<(), ()>(())
            });
            assert!(receipt.is_none());
            assert!(!active());
        }
        let (_, receipt) = observe_project_object(path, || {
            assert!(active());
            let nested =
                std::panic::catch_unwind(|| observe_project_object(path, || Ok::<(), ()>(())));
            assert!(nested.is_err());
            assert!(
                !active(),
                "caught nested attempt must invalidate the outer observation"
            );
            Ok::<(), ()>(())
        });
        assert!(receipt.is_none());
        assert!(!active());
    }

    #[test]
    fn observation_rejects_both_forced_route_nesting_orders() {
        let path = Path::new("unused-observation.o");
        let (_, receipt) = crate::ssa::with_per_family_lowering(|| {
            observe_project_object(path, || {
                assert!(!active());
                Ok::<(), ()>(())
            })
        });
        assert!(receipt.is_none());
        let (_, receipt) = observe_project_object(path, || {
            assert!(active());
            crate::ssa::with_per_family_lowering(|| assert!(!active()));
            assert!(!active(), "leaving the forced path cannot restore evidence");
            Ok::<(), ()>(())
        });
        assert!(receipt.is_none());
        assert!(!active());
    }

    #[test]
    fn observation_never_publishes_without_the_real_emitter_and_clears_after_unwind() {
        let path = Path::new("unused-observation.o");
        let (answer, receipt) = observe_project_object(path, || {
            assert!(active());
            Ok::<i32, ()>(17)
        });
        assert_eq!(answer, Ok(17));
        assert!(receipt.is_none());
        assert!(!active());
        let failure = std::panic::catch_unwind(|| {
            observe_project_object(path, || -> Result<(), ()> {
                assert!(active());
                panic!("scope unwind");
            })
        });
        assert!(failure.is_err());
        assert!(!active());
        let (_, receipt) = observe_project_object(path, || {
            // A commit hook without the actual verified LLVM emission may
            // never synthesize a successful evidence row.
            published(Path::new("unwritten-sibling"), path);
            Ok::<(), ()>(())
        });
        assert!(receipt.is_none());
        assert!(!active());
        let (failure, receipt) = observe_project_object(path, || {
            attempt();
            Err::<(), _>("early emitter error")
        });
        assert_eq!(failure, Err("early emitter error"));
        assert!(receipt.is_none());
        assert!(!active());
    }
}
