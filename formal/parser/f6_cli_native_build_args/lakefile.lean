import Lake
open Lake DSL

package f6_cli_native_build_args where

@[default_target]
lean_lib F6CliNativeBuildArgs where
  roots := #[`F6CliNativeBuildArgs]
