import Lake
open Lake DSL

package f6_nullable_when where
  leanOptions := #[
    ⟨`autoImplicit, false⟩
  ]

@[default_target]
lean_lib F6NullableWhen where
