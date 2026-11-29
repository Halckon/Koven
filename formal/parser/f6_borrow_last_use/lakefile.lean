import Lake
open Lake DSL

package f6_borrow_last_use where
  moreLeanArgs := #["-DwarningAsError=true"]

@[default_target]
lean_lib F6BorrowLastUse where
