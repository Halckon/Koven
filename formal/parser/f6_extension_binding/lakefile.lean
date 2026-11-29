import Lake
open Lake DSL

package f6_extension_binding where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6ExtensionBinding where
