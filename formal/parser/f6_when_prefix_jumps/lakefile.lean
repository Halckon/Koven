import Lake
open Lake DSL

package f6_when_prefix_jumps where
  leanOptions := #[
    ⟨`autoImplicit, false⟩
  ]

@[default_target]
lean_lib F6WhenPrefixJumps where
