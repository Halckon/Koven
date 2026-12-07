#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Zero-LLVM, zero-external-dependency pure algorithm kernel for `lang-codegen`.

pub mod borrow_return_gate;
pub mod call_abi_arity;
pub mod callable_view_admission;
pub mod carry_column_dedup;
pub mod closure_capture_slots;
pub mod closure_root_take_gate;
pub mod decimal_buffer_bound;
pub mod deinit_signature_gate;
pub mod direct_field_disjoint;
pub mod dominance_order_gate;
pub mod e2_occurrence_bounds;
pub mod element_swap_gate;
pub mod inline_nullable_niche;
pub mod inout_alias_disjointness;
pub mod llvm_int_width;
pub mod map_container_admission;
pub mod named_type_identity;
pub mod range_view_admission;
pub mod reborrow_end_gate;
pub mod receiver_field_gate;
pub mod root_exchange_gate;
pub mod runtime_drop_glue_gate;
pub mod scoped_effect_gate;
pub mod scoped_worker_gate;
pub mod ssa_aggregate_union_gate;
pub mod ssa_type_ownership;
pub mod ssa_verify_type_rules;
pub mod string_ownership_operand;
pub mod tagged_union_storage;
pub mod target_layout_align;

#[cfg(test)]
mod borrow_return_gate_tests;
#[cfg(test)]
mod call_abi_arity_tests;
#[cfg(test)]
mod callable_view_admission_tests;
#[cfg(test)]
mod carry_column_dedup_tests;
#[cfg(test)]
mod closure_capture_slots_tests;
#[cfg(test)]
mod closure_root_take_gate_tests;
#[cfg(test)]
mod decimal_buffer_bound_tests;
#[cfg(test)]
mod deinit_signature_gate_tests;
#[cfg(test)]
mod direct_field_disjoint_tests;
#[cfg(test)]
mod dominance_order_gate_tests;
#[cfg(test)]
mod e2_occurrence_bounds_tests;
#[cfg(test)]
mod element_swap_gate_tests;
#[cfg(test)]
mod inline_nullable_niche_tests;
#[cfg(test)]
mod inout_alias_disjointness_tests;
#[cfg(test)]
mod llvm_int_width_tests;
#[cfg(test)]
mod map_container_admission_tests;
#[cfg(test)]
mod named_type_identity_tests;
#[cfg(test)]
mod range_view_admission_tests;
#[cfg(test)]
mod reborrow_end_gate_tests;
#[cfg(test)]
mod receiver_field_gate_tests;
#[cfg(test)]
mod root_exchange_gate_tests;
#[cfg(test)]
mod runtime_drop_glue_gate_tests;
#[cfg(test)]
mod scoped_effect_gate_tests;
#[cfg(test)]
mod scoped_worker_gate_tests;
#[cfg(test)]
mod ssa_aggregate_union_gate_tests;
#[cfg(test)]
mod ssa_type_ownership_tests;
#[cfg(test)]
mod ssa_verify_type_rules_tests;
#[cfg(test)]
mod string_ownership_operand_tests;
#[cfg(test)]
mod tagged_union_storage_tests;
#[cfg(test)]
mod target_layout_align_tests;

pub mod abi_boundary_binding;
#[cfg(kani)]
mod borrow_return_gate_kani;
#[cfg(kani)]
mod call_abi_arity_kani;
#[cfg(kani)]
mod callable_view_admission_kani;
#[cfg(kani)]
mod carry_column_dedup_kani;
#[cfg(kani)]
mod closure_capture_slots_kani;
pub mod closure_escape_gate;
#[cfg(kani)]
mod closure_root_take_gate_kani;
pub mod container_access_contract;
#[cfg(kani)]
mod decimal_buffer_bound_kani;
#[cfg(kani)]
mod deinit_signature_gate_kani;
#[cfg(kani)]
mod direct_field_disjoint_kani;
#[cfg(kani)]
mod dominance_order_gate_kani;
#[cfg(kani)]
mod e2_occurrence_bounds_kani;
#[cfg(kani)]
mod element_swap_gate_kani;
pub mod exclusive_loan_conflict;
pub mod function_header_gate;
#[cfg(kani)]
mod inline_nullable_niche_kani;
#[cfg(kani)]
mod inout_alias_disjointness_kani;
pub mod integer_fits_bound;
pub mod invariant_loop_phase;
#[cfg(kani)]
mod llvm_int_width_kani;
pub mod loan_mutation_contract;
#[cfg(kani)]
mod map_container_admission_kani;
#[cfg(kani)]
mod named_type_identity_kani;
pub mod nested_carrier_gate;
pub mod ownership_consume_gate;
pub mod provider_lease_gate;
#[cfg(kani)]
mod range_view_admission_kani;
#[cfg(kani)]
mod reborrow_end_gate_kani;
#[cfg(kani)]
mod receiver_field_gate_kani;
pub mod rhs_join_gate;
#[cfg(kani)]
mod root_exchange_gate_kani;
#[cfg(kani)]
mod runtime_drop_glue_gate_kani;
pub mod scalar_op_contract;
#[cfg(kani)]
mod scoped_effect_gate_kani;
#[cfg(kani)]
mod scoped_worker_gate_kani;
#[cfg(kani)]
mod ssa_aggregate_union_gate_kani;
#[cfg(kani)]
mod ssa_type_ownership_kani;
#[cfg(kani)]
mod ssa_verify_type_rules_kani;
pub mod storage_op_contract;
#[cfg(kani)]
mod string_ownership_operand_kani;
#[cfg(kani)]
mod tagged_union_storage_kani;
#[cfg(kani)]
mod target_layout_align_kani;
pub mod text_op_contract;
