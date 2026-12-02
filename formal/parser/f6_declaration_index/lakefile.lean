import Lake
open Lake DSL

package f6_declaration_index where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6DeclarationIndex where
