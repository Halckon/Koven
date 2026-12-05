//! Zero-LLVM pure algorithm kernels extracted from `lang-codegen` for F6 dual-track proofs.

#![forbid(unsafe_code)]

pub mod call_abi_arity;
#[cfg(kani)]
mod call_abi_arity_kani;
#[cfg(test)]
mod call_abi_arity_tests;

pub mod inline_nullable_niche;
#[cfg(kani)]
mod inline_nullable_niche_kani;
#[cfg(test)]
mod inline_nullable_niche_tests;

pub mod ssa_type_ownership;
#[cfg(kani)]
mod ssa_type_ownership_kani;
#[cfg(test)]
mod ssa_type_ownership_tests;
