import Lake
open Lake DSL

package f6_lexer_numeric_words where
  leanOptions := #[
    ⟨`autoImplicit, false⟩
  ]

@[default_target]
lean_lib F6LexerNumericWords where
  roots := #[`F6LexerNumericWords]
