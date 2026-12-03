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

pub mod check_args;
#[cfg(kani)]
mod check_args_kani;
#[cfg(test)]
mod check_args_tests;

pub mod format_args;
#[cfg(kani)]
mod format_args_kani;
#[cfg(test)]
mod format_args_tests;

pub mod project_manifest;
#[cfg(kani)]
mod project_manifest_kani;
#[cfg(test)]
mod project_manifest_tests;

pub mod doc_and_source_set;
#[cfg(kani)]
mod doc_and_source_set_kani;
#[cfg(test)]
mod doc_and_source_set_tests;

pub mod native_args;
#[cfg(kani)]
mod native_args_kani;
#[cfg(test)]
mod native_args_tests;

pub mod project_args;
#[cfg(kani)]
mod project_args_kani;
#[cfg(test)]
mod project_args_tests;

pub mod bootstrap_paths;
#[cfg(kani)]
mod bootstrap_paths_kani;
#[cfg(test)]
mod bootstrap_paths_tests;

pub mod root_overlap;
#[cfg(kani)]
mod root_overlap_kani;
#[cfg(test)]
mod root_overlap_tests;

pub mod standard_root;
#[cfg(kani)]
mod standard_root_kani;
#[cfg(test)]
mod standard_root_tests;

pub mod artifact_staging;
#[cfg(kani)]
mod artifact_staging_kani;
#[cfg(test)]
mod artifact_staging_tests;

pub mod build_plan_args;
#[cfg(kani)]
mod build_plan_args_kani;
#[cfg(test)]
mod build_plan_args_tests;

pub mod linker_outcome;
#[cfg(kani)]
mod linker_outcome_kani;
#[cfg(test)]
mod linker_outcome_tests;

pub mod experimental_d10_args;
#[cfg(kani)]
mod experimental_d10_args_kani;
#[cfg(test)]
mod experimental_d10_args_tests;

pub mod project_path_guard;
#[cfg(kani)]
mod project_path_guard_kani;
#[cfg(test)]
mod project_path_guard_tests;

pub mod unit_entry_selection;
#[cfg(kani)]
mod unit_entry_selection_kani;
#[cfg(test)]
mod unit_entry_selection_tests;

pub mod discovery_entry_filter;
#[cfg(kani)]
mod discovery_entry_filter_kani;
#[cfg(test)]
mod discovery_entry_filter_tests;

pub mod machine_diagnostic_schema;
#[cfg(kani)]
mod machine_diagnostic_schema_kani;
#[cfg(test)]
mod machine_diagnostic_schema_tests;

pub mod unit_intake_gate;
#[cfg(kani)]
mod unit_intake_gate_kani;
#[cfg(test)]
mod unit_intake_gate_tests;

pub mod experimental_d10_split;
#[cfg(kani)]
mod experimental_d10_split_kani;
#[cfg(test)]
mod experimental_d10_split_tests;

pub mod resource_intake_policy;
#[cfg(kani)]
mod resource_intake_policy_kani;
#[cfg(test)]
mod resource_intake_policy_tests;

pub mod subcommand_dispatch;
#[cfg(kani)]
mod subcommand_dispatch_kani;
#[cfg(test)]
mod subcommand_dispatch_tests;

pub mod doc_param_mode;
#[cfg(kani)]
mod doc_param_mode_kani;
#[cfg(test)]
mod doc_param_mode_tests;

pub mod manifest_header;
#[cfg(kani)]
mod manifest_header_kani;
#[cfg(test)]
mod manifest_header_tests;

pub mod stderr_newline_join;
#[cfg(kani)]
mod stderr_newline_join_kani;
#[cfg(test)]
mod stderr_newline_join_tests;

pub mod signal_exit_status;
#[cfg(kani)]
mod signal_exit_status_kani;
#[cfg(test)]
mod signal_exit_status_tests;

pub mod source_root_segment_guard;
#[cfg(kani)]
mod source_root_segment_guard_kani;
#[cfg(test)]
mod source_root_segment_guard_tests;

pub mod temp_dir_retry;
#[cfg(kani)]
mod temp_dir_retry_kani;
#[cfg(test)]
mod temp_dir_retry_tests;

pub mod output_preflight;
#[cfg(kani)]
mod output_preflight_kani;
#[cfg(test)]
mod output_preflight_tests;

pub mod linker_driver_args;
#[cfg(kani)]
mod linker_driver_args_kani;
#[cfg(test)]
mod linker_driver_args_tests;

pub mod standard_register_retry;
#[cfg(kani)]
mod standard_register_retry_kani;
#[cfg(test)]
mod standard_register_retry_tests;

pub mod debug_bundle_guard;
#[cfg(kani)]
mod debug_bundle_guard_kani;
#[cfg(test)]
mod debug_bundle_guard_tests;

pub mod parent_dir_fallback;
#[cfg(kani)]
mod parent_dir_fallback_kani;
#[cfg(test)]
mod parent_dir_fallback_tests;

pub mod stage_reserve_retry;
#[cfg(kani)]
mod stage_reserve_retry_kani;
#[cfg(test)]
mod stage_reserve_retry_tests;

pub mod native_single_build_args;
#[cfg(kani)]
mod native_single_build_args_kani;
#[cfg(test)]
mod native_single_build_args_tests;

pub mod native_single_run_args;
#[cfg(kani)]
mod native_single_run_args_kani;
#[cfg(test)]
mod native_single_run_args_tests;

pub mod build_cleanup_exit_status;
#[cfg(kani)]
mod build_cleanup_exit_status_kani;
#[cfg(test)]
mod build_cleanup_exit_status_tests;

pub mod d10_output_locator;
#[cfg(kani)]
mod d10_output_locator_kani;
#[cfg(test)]
mod d10_output_locator_tests;

pub mod project_ko_output_guard;
#[cfg(kani)]
mod project_ko_output_guard_kani;
#[cfg(test)]
mod project_ko_output_guard_tests;

pub mod physical_root_overlap;
#[cfg(kani)]
mod physical_root_overlap_kani;
#[cfg(test)]
mod physical_root_overlap_tests;

pub mod selector_segments_guard;
#[cfg(kani)]
mod selector_segments_guard_kani;
#[cfg(test)]
mod selector_segments_guard_tests;

pub mod package_component_match;
#[cfg(kani)]
mod package_component_match_kani;
#[cfg(test)]
mod package_component_match_tests;

pub mod d10_admission_failure;
#[cfg(kani)]
mod d10_admission_failure_kani;
#[cfg(test)]
mod d10_admission_failure_tests;
