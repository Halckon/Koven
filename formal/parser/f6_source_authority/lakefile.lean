import Lake
open Lake DSL

package f6_source_authority where
  leanOptions := #[
    ⟨`autoImplicit, false⟩
  ]

@[default_target]
lean_lib F6SourceAuthority where
