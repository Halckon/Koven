# Indexed borrow-return admission

> **性质**：实现合同 · **状态**：current · **读取时机**：维护普通 Unit 的索引字段借用返回时 · **唯一真源**：前端验证与 SSA 测试；语言语义以 Guide 为准

Implementation checklist, not a Guide change. The ordinary Unit frontend
remains the authority: a raw result carrying an ownership error cannot
produce an executable. This checklist covers the bounded indexed-field
return, not general borrowed lvalues.

## Proof and publication

1. **Producer.** From the original checked return edge, authenticate the
   signed borrowed source formal and its physical declaration. Record the
   ordered element address, optional middle field, and actual returned leaf.
   The conflict check on the element region is not proof that the element
   itself was returned. Do not publish a field-only origin, use a name match,
   or reconstruct a place from successful LLVM output. Keep the computed
   index and the bounds-check edge attached to their actual expressions.
2. **Caller.** Correlate the executed call with that producer and the
   checked argument/source. Require actual loan acquisition/continuation
   and ordinary planner retirement, not replay, a candidate-only drop,
   or the presence of a syntactically matching binding. For a local owner,
   require validated construction and original owner cleanup rows. An
   empty checked construction set differs from absent evidence.
3. **Ownership result.** Decide the pending obligation while the normal
   facts still exist, before the usual Unit publication gate discards
   facts on failure. On success, publish the real producer and caller
   facts together; on failure, publish the original source diagnostic.
   Do not remove diagnostics after the fact, waive unrelated diagnostics,
   discard deferred cleanup, or mark the Unit valid by an alternate
   CLI/native entry. The ordinary validated ownership check stays in place.
4. **SSA.** Use only the validated Unit and its same-analysis final-type
   receipt. The frozen call plan must agree on both physical instances
   and the exact authored call. Emit and verify the bounds success and
   abort edges; no borrowed leaf may materialize on the abort edge.
   Retirement must follow normal planner order, not a guessed order.

## Why diagnostic evidence cannot be used for admission

Use the normal Unit's prepublication point, before
`formed_publication::finalize`. At that point the ordered producer
projection and the real caller cleanup are both available in the bounded
probe, but still separate from a successful product. The probe materializes
the refusal at the original return span, which makes finalization clear the
ordinary drop/loan facts. The current `IndexedBorrowPreparation` accessor
also *requires* exactly that refusal. Passing a validated Unit to that
accessor cannot make it return a proof, and removing its diagnostic guard
would not restore any of the discarded facts.

Define production delivery independently of that diagnostic accessor. It
must consume the original typed return edge and authenticated planner facts
before finalization, then let validation check the complete ordinary
product. Have ordinary SSA consume only that validated delivery, from the
same type analysis and instance plan. Keep the probe separate for diagnosing
why a pending obligation cannot be discharged. A successful local-owner
proof cannot admit an owned or borrowed formal, or a second unresolved
return in the same Unit.

## Separate caller ownership cases

- **Owned local:** child/result retirement, acquisition end, and one
  owner drop in that order. Both declaration orders and exact cross-file
  source identity are part of the contract.
- **Owned formal:** identify the actual signed Value parameter and owned
  entry entity; verify the exact acquisition and last use. Do not
  substitute a local construction or use borrowed-formal rules.
- **Borrowed formal:** identify the real inherited Shared loan and trace
  it across CFG arguments. Only a locally acquired child can end in the
  callee, or the result's continuation can be returned. Reject any End
  of the inherited loan even under a different SSA block parameter.
  Verify caller reuse and one final owner drop in native execution.

## Reuse the cleanup action stream

The planner already emits the binding end, source retirement, and owner drop
as actions. In `drop_planner/borrow_result.rs`, the planner takes the actual
`binding_end` handle into `publish_retirement`, derives a
`BindingDropCause` from the resulting parent retirement, and passes that cause
to the owner cleanup. `ActionSource::push_with_binding_drop` attaches the
cause to the appended cleanup record. Existing drop causes require an
active matching region or another supported witnessed dependency; a raw
indexed binding does not acquire one automatically. Reuse this chain for
the local-owned caller, with an independently checked region for the
indexed case. Do not put a second event stream in codegen.

The ordinary staging view presently joins a binding transport and a unique
drop by source root. That join is not itself an ordered retirement proof:
the transport and drop are separate projections. The staging code now
reuses the catalog's exact begin → handoff → binding end → source retirement
links when they are present. For one fresh immutable local List, the private probe now ties the
source retirement → owner drop to the same formed owner generation.
The generation is stamped after successful evaluation of the checked List
construction, captured at the actual handoff, and checked at teardown;
it is not carried across ambiguous state joins. A caller that later reads
the List still has a real eventual drop but cannot supply the same-edge
proof. Both variants pass the targeted frontend test. This staging proof
does not itself publish a paired fact in an accepted Unit. Use the qualified call/site and provenance
of the existing observation; a later source offset, a matching root, or
`UnitDropPoint` equality alone cannot authenticate an action. If the owner
remains live on the edge and the planner cannot link a later drop, keep that
case unsupported rather than moving the drop or synthesizing an action.

### First owner-drop slice: a named local on the same statement edge

Use the existing liveness-driven cleanup, not a new drop insertion. When
`end_selected_borrow_bindings` groups retired bindings by backing root,
a unique indexed candidate may carry its exact retirement handle to the
existing owner removal. A second retirement for that root invalidates
this narrow candidate; the normal decision to clean up is unchanged.
Capture the actual named `OwnedValue` still in state on that edge and
check its owner identity again after removal. A moved or still-live root,
a different generation of the same symbol, and a missing emitted cleanup
all fail closed. Retain an actual Drop handle only when the existing
teardown appends it on this edge and the catalog resolves it after the
same retirement. Do not assign borrowed incoming formals this rule.

The existing `DependencyDropCause` shows how to compare owner identities
at removal and validate the appended cleanup. Its published contract also
requires a distinct child-binding retirement, which is not the same
thing as the end of the single indexed-result binding. Reuse its recording
and validation pattern, not its child-retirement contract. Test the proof
with a real ordinary local owner, then change one condition at a time:
a later owner use, a competing binding retirement on the same root, or
a different owner generation. None may produce this same-edge proof.
The first case is not an ownership error by itself; it simply needs a
different, later-drop proof before this route can admit it.

## Unit-wide isolation

A whole-Unit negative now exercises two unrelated same-basename sources:
both declare the same indexed return and caller, but only one caller reads
its owner after retiring the returned binding. Both input orders keep
L0164 on each original return, publish no normal binding transport, and
fail validation. This is a refusal/containment regression, not evidence
that either pair is admitted. The positive multi-pair proof still needs
its own test when ordinary publication supports it.

The staging helper currently destructures both producer and continuity
collections as singletons. Keep that limitation fail-closed during migration;
do not lift it by picking the first row or by matching just a declaration
name. When widening the route, index obligations by the qualified return
edge and caller evidence by the authored call. Treat duplicate evidence for
the same key differently from two independent producer/caller pairs.
Consult the normal planner's binding-end facts, not the replay ends used for
diagnostic investigation.

Add a composed Unit check before claiming general support: two unrelated
indexed returns (including identical source basenames), then replace only one
caller's root or remove its retirement. Only that pair loses its proof; the
whole Unit must still fail to validate. Verify rejection in both source
enumeration orders, without relying on the selected native entry to hide a
failing declaration.

Independently resolve the authored named argument to the exact owner
symbol; typed argument position is not enough. Require one direct call to
the physical producer and check authored references too: a second caller
or a callable-value reference to that producer cannot reuse the cleanup
proof, even if it is unreachable from the selected entry.

The normal planner now constructs a private `CheckedIndexedLocalPair` only
after checking the authored call/use, signed operand, construction evidence,
and causal retirement-to-drop chain together. The diagnostic observation is
a one-way projection from this pair; replay and rejected Unit products do
not construct it. A separate validated Unit accessor authenticates the
positive pair and exact Final type analysis. The ordinary SSA seam now uses
only this accessor and reads its surrounding facts from the same ownership
product. It cannot select diagnostic or replay evidence. On the local
integration candidate, the ordinary Final Unit path resolves one exact
pending obligation before publication. An unmatched obligation retains
the original diagnostic. The ordinary single-file and project CLI consume
only the validated result and its matching final-type receipt.

The admitted caller case is a freshly constructed immutable named local
List with one checked direct call and a same-edge retirement-to-owner-drop
chain. A still-live List, an owned or borrowed caller formal, or multiple
unresolved obligations are outside that admission.

## Default-entry acceptance

Use one candidate on single-file and project entries with a real frozen
call plan. Check exact output and cleanup order, computed bounds and
actual out-of-bounds abort. Wrong source, absent caller proof, foreign
or stale body receipt, and unrelated type/ownership diagnostics must
remain rejected. No program name or fixture shape may stand in for a
proof. Reuse existing unrelated fixtures rather than repeating them.


The 2026-12-08 local candidate passed five checks on each default entry:
successful exact output, genuine out-of-bounds abort before normal output,
and rejection without an executable for a still-live owner, an unrelated
type error, and a wrong declared source. This is local validation, not
evidence for main or Linux CI.
