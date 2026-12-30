//! Library-mode LLVM lowering entrypoints (no synthetic `main`, C ABI wrappers).

use std::path::Path;

use inkwell::{
    attributes::{Attribute, AttributeLoc},
    context::Context,
    module::Linkage,
    targets::FileType,
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::{BasicMetadataValueEnum, FunctionValue, ValueKind},
};
use lang_frontend::source::SourceMap;

use crate::{
    c_abi::{CArgExtension, CLibraryExportPlan, CResultPlan, CScalarType},
    ssa::model::Program,
};

use super::{
    super::{LlvmAdapterError, native_target_machine},
    ModuleLowerer,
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

fn c_scalar_basic_type<'ctx>(context: &'ctx Context, scalar: CScalarType) -> BasicTypeEnum<'ctx> {
    match scalar {
        CScalarType::Bool => context.bool_type().into(),
        CScalarType::Int8 | CScalarType::Uint8 => context.i8_type().into(),
        CScalarType::Int16 | CScalarType::Uint16 => context.i16_type().into(),
        CScalarType::Int32 | CScalarType::Uint32 => context.i32_type().into(),
        CScalarType::Int64 | CScalarType::Uint64 => context.i64_type().into(),
        CScalarType::Float32 => context.f32_type().into(),
        CScalarType::Float64 => context.f64_type().into(),
    }
}

fn apply_ext_attr(
    context: &Context,
    function: FunctionValue<'_>,
    loc: AttributeLoc,
    ext: CArgExtension,
) {
    if let Some(name) = ext.llvm_attribute_name() {
        let kind = Attribute::get_named_enum_kind_id(name);
        if kind != 0 {
            function.add_attribute(loc, context.create_enum_attribute(kind, 0));
        }
    }
}

impl<'ctx, 'llvm, 'ssa, 'sources> ModuleLowerer<'ctx, 'llvm, 'ssa, 'sources> {
    pub(super) fn define_c_export_wrappers(
        &self,
        export_plan: &CLibraryExportPlan,
    ) -> Result<(), LlvmAdapterError> {
        let builder = self.context.create_builder();
        for export in &export_plan.exports {
            let internal_id = export.internal_function.ok_or_else(|| {
                LlvmAdapterError::Build(format!(
                    "C export `{}` is not bound to an SSA function",
                    export.export_name
                ))
            })?;
            let internal = self
                .functions
                .get(&internal_id)
                .ok_or_else(|| {
                    LlvmAdapterError::Build(format!(
                        "missing internal function for C export `{}`",
                        export.export_name
                    ))
                })?
                .value;

            let param_types: Vec<BasicMetadataTypeEnum<'ctx>> = export
                .parameters
                .iter()
                .map(|param| c_scalar_basic_type(self.context, param.ty).into())
                .collect();

            let fn_type = match export.result {
                CResultPlan::Void => self.context.void_type().fn_type(&param_types, false),
                CResultPlan::Direct { ty, .. } => {
                    c_scalar_basic_type(self.context, ty).fn_type(&param_types, false)
                }
            };

            let wrapper =
                self.llvm
                    .add_function(&export.export_name, fn_type, Some(Linkage::External));

            for (idx, param) in export.parameters.iter().enumerate() {
                if let Some(llvm_param) = wrapper.get_nth_param(idx as u32) {
                    llvm_param.set_name(&param.name);
                }
                apply_ext_attr(
                    self.context,
                    wrapper,
                    AttributeLoc::Param(idx as u32),
                    param.extension,
                );
            }
            if let CResultPlan::Direct { extension, .. } = export.result {
                apply_ext_attr(self.context, wrapper, AttributeLoc::Return, extension);
            }

            let entry_bb = self.context.append_basic_block(wrapper, "entry");
            builder.position_at_end(entry_bb);

            let mut call_args: Vec<BasicMetadataValueEnum<'ctx>> =
                Vec::with_capacity(export.parameters.len());
            for (idx, param) in export.parameters.iter().enumerate() {
                let llvm_param = wrapper
                    .get_nth_param(idx as u32)
                    .expect("wrapper parameter count matches export plan");
                if param.internal_shared_slot {
                    let slot_ty = c_scalar_basic_type(self.context, param.ty);
                    let slot = builder.build_alloca(slot_ty, &format!("{}_slot", param.name))?;
                    builder.build_store(slot, llvm_param)?;
                    call_args.push(slot.into());
                } else {
                    call_args.push(llvm_param.into());
                }
            }
            let call_site = builder.build_call(internal, &call_args, "")?;

            match export.result {
                CResultPlan::Void => {
                    builder.build_return(None)?;
                }
                CResultPlan::Direct { .. } => {
                    let ret_val = match call_site.try_as_basic_value() {
                        ValueKind::Basic(value) => value,
                        ValueKind::Instruction(_) => {
                            return Err(LlvmAdapterError::Build(format!(
                                "C export `{}` expected scalar return value from internal function",
                                export.export_name
                            )));
                        }
                    };
                    builder.build_return(Some(&ret_val))?;
                }
            }
        }
        Ok(())
    }
}
