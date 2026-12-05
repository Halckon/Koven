//! Koven 语言服务器入口。

mod analysis;
mod code_actions;
mod code_actions_kernel;
#[cfg(kani)]
mod code_actions_kernel_kani;
#[cfg(test)]
mod code_actions_kernel_tests;
mod completion;
mod definition;
mod diagnostic_adapter;
mod diagnostic_adapter_kernel;
#[cfg(kani)]
mod diagnostic_adapter_kernel_kani;
#[cfg(test)]
mod diagnostic_adapter_kernel_tests;
mod formatting;
mod ide_features;
mod navigation_extras;
mod position_adapter;
mod position_adapter_kernel;
#[cfg(kani)]
mod position_adapter_kernel_kani;
#[cfg(test)]
mod position_adapter_kernel_tests;
mod rename;
mod rename_kernel;
#[cfg(kani)]
mod rename_kernel_kani;
#[cfg(test)]
mod rename_kernel_tests;
mod scope_query;
mod scope_query_kernel;
#[cfg(kani)]
mod scope_query_kernel_kani;
#[cfg(test)]
mod scope_query_kernel_tests;
mod semantic_tokens;
mod semantic_tokens_kernel;
#[cfg(kani)]
mod semantic_tokens_kernel_kani;
#[cfg(test)]
mod semantic_tokens_kernel_tests;
mod server;
mod signature_help;
mod signature_help_kernel;
#[cfg(kani)]
mod signature_help_kernel_kani;
#[cfg(test)]
mod signature_help_kernel_tests;
mod source_set;
mod source_set_kernel;
#[cfg(kani)]
mod source_set_kernel_kani;
#[cfg(test)]
mod source_set_kernel_tests;
mod symbols;
mod symbols_kernel;
#[cfg(kani)]
mod symbols_kernel_kani;
#[cfg(test)]
mod symbols_kernel_tests;
mod unit_analysis_snapshot;
mod unit_session;
mod workspace_manifest;
mod workspace_manifest_kernel;
#[cfg(kani)]
mod workspace_manifest_kernel_kani;
#[cfg(test)]
mod workspace_manifest_kernel_tests;

use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let mut options = server::ServerOptions::default();
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--workspace-manifest" => options.workspace_manifest = true,
            "--diagnostic-context" => options.diagnostic_context = true,
            other => {
                return Err(format!("unsupported lang-lsp argument: {other}").into());
            }
        }
    }
    let (connection, io_threads) = lsp_server::Connection::stdio();
    server::run_with_options(connection, options)?;
    io_threads.join()?;
    Ok(())
}

mod completion_kernel;
#[cfg(kani)]
mod completion_kernel_kani;
#[cfg(test)]
mod completion_kernel_tests;
mod definition_kernel;
#[cfg(kani)]
mod definition_kernel_kani;
#[cfg(test)]
mod definition_kernel_tests;
mod ide_features_kernel;
#[cfg(kani)]
mod ide_features_kernel_kani;
#[cfg(test)]
mod ide_features_kernel_tests;
mod navigation_extras_kernel;
#[cfg(kani)]
mod navigation_extras_kernel_kani;
#[cfg(test)]
mod navigation_extras_kernel_tests;
mod server_kernel;
#[cfg(kani)]
mod server_kernel_kani;
#[cfg(test)]
mod server_kernel_tests;
#[cfg(test)]
mod single_file_oracle;
mod unit_session_kernel;
#[cfg(kani)]
mod unit_session_kernel_kani;
#[cfg(test)]
mod unit_session_kernel_tests;
