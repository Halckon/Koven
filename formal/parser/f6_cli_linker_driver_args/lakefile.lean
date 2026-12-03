import Lake
open Lake DSL

package f6_cli_linker_driver_args where

@[default_target]
lean_lib F6CliLinkerDriverArgs where
  roots := #[`F6CliLinkerDriverArgs]
