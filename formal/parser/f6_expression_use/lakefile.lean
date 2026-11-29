import Lake
open Lake DSL

package f6_expression_use where
  leanOptions := #[
    ⟨`autoImplicit, false⟩
  ]

@[default_target]
lean_lib F6ExpressionUse where
