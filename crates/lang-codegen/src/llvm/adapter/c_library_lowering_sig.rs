//! C ABI export wrapper LLVM signature declaration and attribute wiring.

use inkwell::{
    AddressSpace,
    attributes::{Attribute, AttributeLoc},
    context::Context,
    module::Linkage,
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::FunctionValue,
};

use crate::c_abi::{CArgExtension, CFnAbiPlan, CParamPassing, CResultPlan, CScalarType};

use super::super::super::LlvmAdapterError;
use super::super::ModuleLowerer;

/// Declared external C ABI wrapper function and indices of any trailing out-parameters.
pub(super) struct DeclaredWrapper<'ctx> {
    pub(super) function: FunctionValue<'ctx>,
    pub(super) out_buf_base: Option<u32>,
    pub(super) out_nullable_idx: Option<u32>,
    pub(super) out_pod_idx: Option<u32>,
}

pub(super) fn c_scalar_basic_type<'ctx>(
    context: &'ctx Context,
    scalar: CScalarType,
) -> BasicTypeEnum<'ctx> {
    match scalar {
        CScalarType::Bool => context.bool_type().into(),
        CScalarType::Int8 | CScalarType::Uint8 => context.i8_type().into(),
        CScalarType::Int16 | CScalarType::Uint16 => context.i16_type().into(),
        CScalarType::Char | CScalarType::Int32 | CScalarType::Uint32 => context.i32_type().into(),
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
    pub(super) fn declare_c_export_wrapper(
        &self,
        export: &CFnAbiPlan,
    ) -> Result<DeclaredWrapper<'ctx>, LlvmAdapterError> {
        let ptr_type = self.context.ptr_type(AddressSpace::default());
        let size_type = self.runtime.size_type();

        let mut param_types: Vec<BasicMetadataTypeEnum<'ctx>> = Vec::new();
        for param in &export.parameters {
            match param.passing {
                CParamPassing::ByValue => {
                    let scalar = param.ty.ok_or_else(|| {
                        LlvmAdapterError::Build("missing scalar type for ByValue param".into())
                    })?;
                    param_types.push(c_scalar_basic_type(self.context, scalar).into());
                }
                CParamPassing::InOutPointer
                | CParamPassing::NullableScalarPtr
                | CParamPassing::PodStructConstPtr(_)
                | CParamPassing::PodStructInOutPtr(_)
                | CParamPassing::NullablePodStructPtr(_)
                | CParamPassing::OpaqueHandlePtr(_)
                | CParamPassing::NullableOpaqueHandlePtr(_)
                | CParamPassing::OpaqueHandleInOutPtr(_)
                | CParamPassing::NullableOpaqueHandleInOutPtr(_) => {
                    param_types.push(ptr_type.into());
                }
                CParamPassing::StringView
                | CParamPassing::ScalarSliceView
                | CParamPassing::PodStructSliceView(_) => {
                    param_types.push(ptr_type.into());
                    param_types.push(size_type.into());
                }
                CParamPassing::CallbackFn(_)
                | CParamPassing::NullableScalarInOutPtr
                | CParamPassing::NullablePodStructInOutPtr(_) => {
                    param_types.push(ptr_type.into());
                    param_types.push(ptr_type.into());
                }
                CParamPassing::InOutStringBuffer => {
                    param_types.push(ptr_type.into());
                    param_types.push(size_type.into());
                    param_types.push(ptr_type.into());
                }
                CParamPassing::NullableStringView
                | CParamPassing::NullableScalarSliceView
                | CParamPassing::NullablePodStructSliceView(_) => {
                    param_types.push(ptr_type.into());
                    param_types.push(size_type.into());
                    param_types.push(self.context.bool_type().into());
                }
            }
        }

        match export.result {
            CResultPlan::StringBuffer | CResultPlan::NullableStringBuffer => {
                param_types.push(ptr_type.into());
                param_types.push(size_type.into());
                param_types.push(ptr_type.into());
            }
            CResultPlan::NullableScalarOut { .. }
            | CResultPlan::PodStructOut { .. }
            | CResultPlan::NullablePodStructOut { .. } => {
                param_types.push(ptr_type.into());
            }
            CResultPlan::Direct { .. }
            | CResultPlan::OpaqueHandleOut { .. }
            | CResultPlan::NullableOpaqueHandleOut { .. }
                if export.has_inout_string() =>
            {
                param_types.push(ptr_type.into());
            }
            CResultPlan::Void
            | CResultPlan::Direct { .. }
            | CResultPlan::OpaqueHandleOut { .. }
            | CResultPlan::NullableOpaqueHandleOut { .. } => {}
        }

        let fn_type = if export.has_inout_string() {
            self.context.i32_type().fn_type(&param_types, false)
        } else {
            match export.result {
                CResultPlan::Void | CResultPlan::PodStructOut { .. } => {
                    self.context.void_type().fn_type(&param_types, false)
                }
                CResultPlan::Direct { ty, .. } => {
                    c_scalar_basic_type(self.context, ty).fn_type(&param_types, false)
                }
                CResultPlan::StringBuffer | CResultPlan::NullableStringBuffer => {
                    self.context.i32_type().fn_type(&param_types, false)
                }
                CResultPlan::NullableScalarOut { .. }
                | CResultPlan::NullablePodStructOut { .. } => {
                    self.context.bool_type().fn_type(&param_types, false)
                }
                CResultPlan::OpaqueHandleOut { .. }
                | CResultPlan::NullableOpaqueHandleOut { .. } => {
                    ptr_type.fn_type(&param_types, false)
                }
            }
        };

        let wrapper = self
            .llvm
            .add_function(&export.export_name, fn_type, Some(Linkage::External));

        // Intentionally do NOT attach `nonnull` on pointer parameters so LLVM
        // cannot fold away our runtime null-pointer boundary checks.
        let mut phys_idx = 0u32;
        for param in &export.parameters {
            match param.passing {
                CParamPassing::ByValue
                | CParamPassing::InOutPointer
                | CParamPassing::NullableScalarPtr
                | CParamPassing::PodStructConstPtr(_)
                | CParamPassing::PodStructInOutPtr(_)
                | CParamPassing::NullablePodStructPtr(_)
                | CParamPassing::OpaqueHandlePtr(_)
                | CParamPassing::NullableOpaqueHandlePtr(_)
                | CParamPassing::OpaqueHandleInOutPtr(_)
                | CParamPassing::NullableOpaqueHandleInOutPtr(_) => {
                    if let Some(llvm_param) = wrapper.get_nth_param(phys_idx) {
                        llvm_param.set_name(&param.name);
                    }
                    apply_ext_attr(
                        self.context,
                        wrapper,
                        AttributeLoc::Param(phys_idx),
                        param.extension,
                    );
                    phys_idx += 1;
                }
                CParamPassing::StringView
                | CParamPassing::ScalarSliceView
                | CParamPassing::PodStructSliceView(_) => {
                    if let Some(ptr_param) = wrapper.get_nth_param(phys_idx) {
                        ptr_param.set_name(&format!("{}_ptr", param.name));
                    }
                    if let Some(len_param) = wrapper.get_nth_param(phys_idx + 1) {
                        len_param.set_name(&format!("{}_len", param.name));
                    }
                    phys_idx += 2;
                }
                CParamPassing::CallbackFn(_) => {
                    if let Some(fn_param) = wrapper.get_nth_param(phys_idx) {
                        fn_param.set_name(&format!("{}_fn", param.name));
                    }
                    if let Some(data_param) = wrapper.get_nth_param(phys_idx + 1) {
                        data_param.set_name(&format!("{}_data", param.name));
                    }
                    phys_idx += 2;
                }
                CParamPassing::NullableScalarInOutPtr
                | CParamPassing::NullablePodStructInOutPtr(_) => {
                    if let Some(val_param) = wrapper.get_nth_param(phys_idx) {
                        val_param.set_name(&format!("{}_val", param.name));
                    }
                    if let Some(present_param) = wrapper.get_nth_param(phys_idx + 1) {
                        present_param.set_name(&format!("{}_present", param.name));
                    }
                    phys_idx += 2;
                }
                CParamPassing::NullableStringView
                | CParamPassing::NullableScalarSliceView
                | CParamPassing::NullablePodStructSliceView(_) => {
                    for (offset, suffix) in [(0, "ptr"), (1, "len"), (2, "present")] {
                        if let Some(p) = wrapper.get_nth_param(phys_idx + offset) {
                            p.set_name(&format!("{}_{suffix}", param.name));
                        }
                    }
                    apply_ext_attr(
                        self.context,
                        wrapper,
                        AttributeLoc::Param(phys_idx + 2),
                        CArgExtension::for_scalar(export.target, CScalarType::Bool),
                    );
                    phys_idx += 3;
                }
                CParamPassing::InOutStringBuffer => {
                    for (offset, suffix) in [(0, "ptr"), (1, "cap"), (2, "len")] {
                        if let Some(p) = wrapper.get_nth_param(phys_idx + offset) {
                            p.set_name(&format!("{}_{suffix}", param.name));
                        }
                    }
                    phys_idx += 3;
                }
            }
        }
        let out_buf_base = if matches!(
            export.result,
            CResultPlan::StringBuffer | CResultPlan::NullableStringBuffer
        ) {
            let base = phys_idx;
            if let Some(p) = wrapper.get_nth_param(base) {
                p.set_name("out_ptr");
            }
            if let Some(p) = wrapper.get_nth_param(base + 1) {
                p.set_name("out_cap");
            }
            if let Some(p) = wrapper.get_nth_param(base + 2) {
                p.set_name("out_len");
            }
            Some(base)
        } else {
            None
        };
        let out_nullable_idx = if matches!(
            export.result,
            CResultPlan::NullableScalarOut { .. } | CResultPlan::NullablePodStructOut { .. }
        ) {
            let idx = phys_idx;
            if let Some(p) = wrapper.get_nth_param(idx) {
                p.set_name("out_val");
            }
            Some(idx)
        } else {
            None
        };
        let out_pod_idx = if matches!(export.result, CResultPlan::PodStructOut { .. })
            || (export.has_inout_string()
                && matches!(
                    export.result,
                    CResultPlan::Direct { .. }
                        | CResultPlan::OpaqueHandleOut { .. }
                        | CResultPlan::NullableOpaqueHandleOut { .. }
                )) {
            let idx = phys_idx;
            if let Some(p) = wrapper.get_nth_param(idx) {
                p.set_name("out_val");
            }
            Some(idx)
        } else {
            None
        };
        match export.result {
            CResultPlan::Direct { extension, .. } if !export.has_inout_string() => {
                apply_ext_attr(self.context, wrapper, AttributeLoc::Return, extension);
            }
            CResultPlan::Direct { .. } => {}
            CResultPlan::NullableScalarOut { .. } | CResultPlan::NullablePodStructOut { .. }
                if !export.has_inout_string() =>
            {
                apply_ext_attr(
                    self.context,
                    wrapper,
                    AttributeLoc::Return,
                    CArgExtension::for_scalar(export.target, CScalarType::Bool),
                );
            }
            CResultPlan::NullableScalarOut { .. } | CResultPlan::NullablePodStructOut { .. } => {}
            CResultPlan::Void
            | CResultPlan::StringBuffer
            | CResultPlan::NullableStringBuffer
            | CResultPlan::PodStructOut { .. }
            | CResultPlan::OpaqueHandleOut { .. }
            | CResultPlan::NullableOpaqueHandleOut { .. } => {}
        }

        Ok(DeclaredWrapper {
            function: wrapper,
            out_buf_base,
            out_nullable_idx,
            out_pod_idx,
        })
    }
}
