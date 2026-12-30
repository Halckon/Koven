//! Library-mode LLVM lowering entrypoints (no synthetic `main`, C ABI v0.1 wrappers).

use std::path::Path;

use inkwell::{context::Context, targets::FileType};
use lang_frontend::source::SourceMap;

use crate::{c_abi::CLibraryExportPlan, ssa::model::Program};

use super::{
    super::{LlvmAdapterError, native_target_machine},
    module_lowering::lower_verified_module,
};

#[cfg(test)]
pub(crate) fn render_verified_library_program_with_debug(
    program: &Program,
    sources: &SourceMap,
    c_exports: &CLibraryExportPlan,
) -> Result<String, LlvmAdapterError> {
    let (triple, target_machine) = native_target_machine()?;
    let context = Context::create();
    let llvm_module = lower_verified_module(
        &context,
        program,
        None,
        Some(c_exports),
        Some(sources),
        &triple,
        &target_machine,
    )?;
    Ok(llvm_module.print_to_string().to_string())
}

pub(crate) fn emit_verified_library_object(
    program: &Program,
    sources: &SourceMap,
    c_exports: &CLibraryExportPlan,
    path: &Path,
) -> Result<(), LlvmAdapterError> {
    let (triple, target_machine) = native_target_machine()?;
    let context = Context::create();
    let llvm_module = lower_verified_module(
        &context,
        program,
        None,
        Some(c_exports),
        Some(sources),
        &triple,
        &target_machine,
    )?;
    let object = target_machine
        .write_to_memory_buffer(&llvm_module, FileType::Object)
        .map_err(|error| LlvmAdapterError::Object(error.to_string()))?;
    std::fs::write(path, object.as_slice())
        .map_err(|error| LlvmAdapterError::Object(format!("write library object: {error}")))
}
