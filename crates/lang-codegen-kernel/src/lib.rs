#![forbid(unsafe_code)]
#![warn(missing_docs)]
//! Zero-LLVM, zero-external-dependency pure algorithm kernel for `lang-codegen`.

pub mod call_abi_arity;
pub mod deinit_signature_gate;
pub mod e2_occurrence_bounds;
pub mod inline_nullable_niche;
pub mod llvm_int_width;
pub mod ssa_type_ownership;
pub mod ssa_verify_type_rules;
pub mod tagged_union_storage;
pub mod target_layout_align;

#[cfg(test)]
mod call_abi_arity_tests;
#[cfg(test)]
mod deinit_signature_gate_tests;
#[cfg(test)]
mod e2_occurrence_bounds_tests;
#[cfg(test)]
mod inline_nullable_niche_tests;
#[cfg(test)]
mod llvm_int_width_tests;
#[cfg(test)]
mod ssa_type_ownership_tests;
#[cfg(test)]
mod ssa_verify_type_rules_tests;
#[cfg(test)]
mod tagged_union_storage_tests;
#[cfg(test)]
mod target_layout_align_tests;

#[cfg(kani)]
mod call_abi_arity_kani;
#[cfg(kani)]
mod deinit_signature_gate_kani;
#[cfg(kani)]
mod e2_occurrence_bounds_kani;
#[cfg(kani)]
mod inline_nullable_niche_kani;
#[cfg(kani)]
mod llvm_int_width_kani;
#[cfg(kani)]
mod ssa_type_ownership_kani;
#[cfg(kani)]
mod ssa_verify_type_rules_kani;
#[cfg(kani)]
mod tagged_union_storage_kani;
#[cfg(kani)]
mod target_layout_align_kani;
