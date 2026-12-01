//! Koven 语言服务器入口。

mod analysis;
mod code_actions;
mod completion;
mod completion_kernel;
#[cfg(kani)]
mod completion_kernel_kani;
#[cfg(test)]
mod completion_kernel_tests;
mod definition;
mod definition_kernel;
#[cfg(kani)]
mod definition_kernel_kani;
#[cfg(test)]
mod definition_kernel_tests;
mod diagnostic_adapter;
mod formatting;
mod ide_features;
mod ide_features_kernel;
#[cfg(kani)]
mod ide_features_kernel_kani;
#[cfg(test)]
mod ide_features_kernel_tests;
mod navigation_extras;
mod navigation_extras_kernel;
#[cfg(kani)]
mod navigation_extras_kernel_kani;
#[cfg(test)]
mod navigation_extras_kernel_tests;
mod position_adapter;
mod rename;
mod scope_query;
mod semantic_tokens;
mod server;
mod server_kernel;
#[cfg(kani)]
mod server_kernel_kani;
#[cfg(test)]
mod server_kernel_tests;
mod signature_help;
mod source_set;
mod symbols;
mod unit_analysis_snapshot;
mod unit_session;
mod unit_session_kernel;
#[cfg(kani)]
mod unit_session_kernel_kani;
#[cfg(test)]
mod unit_session_kernel_tests;
mod workspace_manifest;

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

#[cfg(test)]
mod single_file_oracle;
