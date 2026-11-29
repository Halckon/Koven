//! SPEC-0211：循环 provider 的 source 与 element 必须保持借用能力。
#[path = "support/parser_test_assertions.rs"]
mod parser_test_assertions;

#[path = "ownership_iteration/elvis_continuations.rs"]
mod elvis_continuations;
#[path = "ownership_iteration/nested_instance_replay.rs"]
mod nested_instance_replay;
#[path = "ownership_iteration/phi_layout.rs"]
mod phi_layout;
#[path = "ownership_iteration/prior_owned_instances.rs"]
mod prior_owned_instances;
#[path = "ownership_iteration/recursive_capture_graph.rs"]
mod recursive_capture_graph;
#[path = "ownership_iteration/replacement_snapshots.rs"]
mod replacement_snapshots;

#[path = "ownership_iteration/conditional_source_unit.rs"]
mod conditional_source_unit;

#[path = "ownership_iteration/loop_choice_unit.rs"]
mod loop_choice_unit;

#[path = "ownership_iteration/control_exits_unit.rs"]
mod control_exits_unit;

#[path = "ownership_iteration/closed_while_owner_unit.rs"]
mod closed_while_owner_unit;

#[path = "ownership_iteration/invariant_while_owner_unit.rs"]
mod invariant_while_owner_unit;

#[path = "ownership_iteration/invariant_break_owner_unit.rs"]
mod invariant_break_owner_unit;

#[path = "ownership_iteration/invariant_split_continue_owner_unit.rs"]
mod invariant_split_continue_owner_unit;

#[path = "ownership_iteration/invariant_split_exits_owner_unit.rs"]
mod invariant_split_exits_owner_unit;

#[path = "ownership_iteration/invariant_normal_join_owner_unit.rs"]
mod invariant_normal_join_owner_unit;

#[path = "ownership_iteration/invariant_mixed_join_owner_unit.rs"]
mod invariant_mixed_join_owner_unit;

#[path = "ownership_iteration/invariant_suffix_owner_unit.rs"]
mod invariant_suffix_owner_unit;

#[path = "ownership_iteration/invariant_break_suffix_owner_unit.rs"]
mod invariant_break_suffix_owner_unit;

#[path = "ownership_iteration/loop_negated_conditions_unit.rs"]
mod loop_negated_conditions_unit;

#[path = "ownership_iteration/invariant_continue_suffix_owner_unit.rs"]
mod invariant_continue_suffix_owner_unit;

#[path = "ownership_iteration/loop_input_alias_unit.rs"]
mod loop_input_alias_unit;

#[path = "ownership_iteration/loop_input_alias_conditional_unit.rs"]
mod loop_input_alias_conditional_unit;

#[path = "ownership_iteration/loop_replace_break_unit.rs"]
mod loop_replace_break_unit;

// This target needs the helper with parsed and name evidence, not the short wrapper.
#[expect(dead_code)]
#[path = "support/nullable_ownership_unit.rs"]
mod unit_ownership_evidence;

#[path = "support/iteration_unit_evidence.rs"]
mod iteration_unit_evidence;
use iteration_unit_evidence::with_iteration_unit_evidence;

#[path = "ownership_iteration/exact_phi_comparison.rs"]
mod exact_phi_comparison;
