import Lake
open Lake DSL

package f6_handoff_gate where
  leanOptions := #[
    ⟨`autoImplicit, false⟩
  ]

@[default_target]
lean_lib F6HandoffGate where
