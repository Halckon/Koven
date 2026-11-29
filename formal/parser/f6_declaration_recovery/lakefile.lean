import Lake
open Lake DSL

package f6_declaration_recovery where
  leanOptions := #[
    ⟨`autoImplicit, false⟩
  ]

@[default_target]
lean_lib F6DeclarationRecovery where
  roots := #[`F6DeclarationRecovery]
