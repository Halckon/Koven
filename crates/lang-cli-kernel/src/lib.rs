//! `kovenc` CLI 零 LLVM 依赖纯算法共享内核。
//!
//! 本 crate 仅依赖 Rust 标准库且禁止 `unsafe`，供 `crates/lang-cli` 生产路径、
//! 单元测试与无 LLVM 环境下的 Kani 有界模型检验共享。

#![forbid(unsafe_code)]

pub mod cli_args;
#[cfg(kani)]
mod cli_args_kani;
#[cfg(test)]
mod cli_args_tests;

pub mod diagnostic_escape;
#[cfg(kani)]
mod diagnostic_escape_kani;
#[cfg(test)]
mod diagnostic_escape_tests;

pub mod run_control;
#[cfg(kani)]
mod run_control_kani;
#[cfg(test)]
mod run_control_tests;
