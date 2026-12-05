import Lake
open Lake DSL

package f6_cli_parent_dir_fallback where

@[default_target]
lean_lib F6CliParentDirFallback where
  roots := #[`F6CliParentDirFallback]
