import Lake
open Lake DSL

package f6_lexer_modes where
  leanOptions := #[
    ⟨`autoImplicit, false⟩
  ]

@[default_target]
lean_lib F6LexerModes where
  roots := #[`F6LexerModes]
