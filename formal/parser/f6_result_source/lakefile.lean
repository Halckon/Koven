import Lake
open Lake DSL

package f6_result_source where
  leanOptions := #[
    ⟨`autoImplicit, false⟩
  ]

@[default_target]
lean_lib F6ResultSource where
