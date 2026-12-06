#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Zero-LLVM, zero-external-dependency pure algorithm kernel for `lang-codegen`.

pub mod call_abi_arity;
pub mod callable_view_admission;
pub mod carry_column_dedup;
pub mod closure_capture_slots;
pub mod decimal_buffer_bound;
pub mod deinit_signature_gate;
pub mod dominance_order_gate;
pub mod e2_occurrence_bounds;
pub mod inline_nullable_niche;
pub mod inout_alias_disjointness;
pub mod llvm_int_width;
pub mod map_container_admission;
pub mod named_type_identity;
pub mod range_view_admission;
pub mod scoped_effect_gate;
pub mod ssa_aggregate_union_gate;
pub mod ssa_type_ownership;
pub mod ssa_verify_type_rules;
pub mod string_ownership_operand;
pub mod tagged_union_storage;
pub mod target_layout_align;

#[cfg(test)]
mod call_abi_arity_tests;
#[cfg(test)]
mod callable_view_admission_tests;
#[cfg(test)]
mod carry_column_dedup_tests;
#[cfg(test)]
mod closure_capture_slots_tests;
#[cfg(test)]
mod decimal_buffer_bound_tests;
#[cfg(test)]
mod deinit_signature_gate_tests;
#[cfg(test)]
mod dominance_order_gate_tests;
#[cfg(test)]
mod e2_occurrence_bounds_tests;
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
mod scoped_effect_gate_tests;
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

#[cfg(kani)]
mod call_abi_arity_kani;
#[cfg(kani)]
mod callable_view_admission_kani;
#[cfg(kani)]
mod carry_column_dedup_kani;
#[cfg(kani)]
mod closure_capture_slots_kani;
#[cfg(kani)]
mod decimal_buffer_bound_kani;
#[cfg(kani)]
mod deinit_signature_gate_kani;
#[cfg(kani)]
mod dominance_order_gate_kani;
#[cfg(kani)]
mod e2_occurrence_bounds_kani;
#[cfg(kani)]
mod inline_nullable_niche_kani;
#[cfg(kani)]
mod inout_alias_disjointness_kani;
#[cfg(kani)]
mod llvm_int_width_kani;
#[cfg(kani)]
mod map_container_admission_kani;
#[cfg(kani)]
mod named_type_identity_kani;
#[cfg(kani)]
mod range_view_admission_kani;
#[cfg(kani)]
mod scoped_effect_gate_kani;
#[cfg(kani)]
mod ssa_aggregate_union_gate_kani;
#[cfg(kani)]
mod ssa_type_ownership_kani;
#[cfg(kani)]
mod ssa_verify_type_rules_kani;
#[cfg(kani)]
mod string_ownership_operand_kani;
#[cfg(kani)]
mod tagged_union_storage_kani;
#[cfg(kani)]
mod target_layout_align_kani;
