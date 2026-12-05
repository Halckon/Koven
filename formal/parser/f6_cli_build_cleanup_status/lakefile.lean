import Lake
open Lake DSL

package f6_cli_build_cleanup_status where

@[default_target]
lean_lib F6CliBuildCleanupStatus where
  roots := #[`F6CliBuildCleanupStatus]
