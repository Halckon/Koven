import Lake
open Lake DSL

package f6_when_compound where
  leanOptions := #[
    ⟨`autoImplicit, false⟩
  ]

@[default_target]
lean_lib F6WhenCompound where
  roots := #[`F6WhenCompound]
