//! Concrete closure value construction and indirect invocation.

use inkwell::{
    attributes::{Attribute, AttributeLoc},
    builder::Builder,
    types::FunctionType,
    values::{
        BasicMetadataValueEnum, BasicValueEnum, CallSiteValue, FunctionValue, PointerValue,
        StructValue, ValueKind,
    },
};

use crate::ssa::model::{Module, SsaTypeId, SsaTypeKind};

use super::{LlvmAdapterError, type_map::TypeMap};

pub(super) fn function_address(target: FunctionValue<'_>) -> PointerValue<'_> {
    target.as_global_value().as_pointer_value()
}

pub(super) fn construct<'ctx>(
    builder: &Builder<'ctx>,
    types: &TypeMap<'ctx>,
    closure: SsaTypeId,
    target: FunctionValue<'ctx>,
    captures: &[BasicValueEnum<'ctx>],
    name: &str,
) -> Result<StructValue<'ctx>, LlvmAdapterError> {
    let layout = types.closure_layout(closure)?;
    let mut environment = layout.environment.const_zero();
    for (index, capture) in captures.iter().enumerate() {
        environment = builder
            .build_insert_value(
                environment,
                *capture,
                index as u32,
                &format!("{name}.capture{index}"),
            )?
            .into_struct_value();
    }
    let with_function = builder
        .build_insert_value(
            layout.value.const_zero(),
            function_address(target),
            0,
            &format!("{name}.function"),
        )?
        .into_struct_value();
    let value = builder
        .build_insert_value(
            with_function,
            environment,
            1,
            &format!("{name}.environment"),
        )?
        .into_struct_value();
    value.set_name(name);
    Ok(value)
}

pub(super) fn invoke<'ctx>(
    builder: &Builder<'ctx>,
    module: &Module,
    types: &TypeMap<'ctx>,
    callable_type: SsaTypeId,
    callable: BasicValueEnum<'ctx>,
    arguments: &[BasicValueEnum<'ctx>],
    name: &str,
) -> Result<Option<BasicValueEnum<'ctx>>, LlvmAdapterError> {
    let prepared = prepare(builder, module, types, callable_type, callable, name)?;
    invoke_prepared(builder, &prepared, arguments, name)
}

/// Physical call preparation is independent of logical invocation, so loops can reuse storage.
pub(super) struct PreparedCallable<'ctx> {
    function: PointerValue<'ctx>,
    environment: Option<PointerValue<'ctx>>,
    function_type: inkwell::types::FunctionType<'ctx>,
    returns_void: bool,
    never_returns: bool,
}

pub(super) fn prepare<'ctx>(
    builder: &Builder<'ctx>,
    module: &Module,
    types: &TypeMap<'ctx>,
    callable_type: SsaTypeId,
    callable: BasicValueEnum<'ctx>,
    name: &str,
) -> Result<PreparedCallable<'ctx>, LlvmAdapterError> {
    let signature = module
        .callable_signature(callable_type)
        .or_else(|| module.callable_view_signature(callable_type))
        .ok_or_else(|| {
            LlvmAdapterError::InvalidSsa(
                "indirect call operand has no callable signature".to_owned(),
            )
        })?;
    let (function, environment) = match module.type_kind(callable_type) {
        Some(SsaTypeKind::FunctionPointer { .. }) => (callable.into_pointer_value(), None),
        Some(SsaTypeKind::ConcreteClosure { .. }) => {
            let callable = callable.into_struct_value();
            let function = builder
                .build_extract_value(callable, 0, &format!("{name}.function"))?
                .into_pointer_value();
            let environment = builder
                .build_extract_value(callable, 1, &format!("{name}.environment"))?
                .into_struct_value();
            let storage = super::stack_slot::entry_alloca(
                builder,
                environment.get_type(),
                &format!("{name}.environment.storage"),
            )?;
            builder.build_store(storage, environment)?;
            (function, Some(storage))
        }
        // ADR-0034: a loaded view descriptor already holds the environment pointer.
        Some(SsaTypeKind::CallableView { .. }) => {
            let descriptor = callable.into_struct_value();
            let function = builder
                .build_extract_value(descriptor, 0, &format!("{name}.code"))?
                .into_pointer_value();
            let environment = builder
                .build_extract_value(descriptor, 1, &format!("{name}.env"))?
                .into_pointer_value();
            (function, Some(environment))
        }
        _ => {
            return Err(LlvmAdapterError::InvalidSsa(
                "indirect call operand type is not callable".to_owned(),
            ));
        }
    };
    let function_type = types.callable_function_type(signature, environment.is_some())?;
    Ok(PreparedCallable {
        function,
        environment,
        function_type,
        returns_void: signature.returns.is_empty(),
        never_returns: signature.never_returns,
    })
}

pub(super) fn invoke_prepared<'ctx>(
    builder: &Builder<'ctx>,
    prepared: &PreparedCallable<'ctx>,
    arguments: &[BasicValueEnum<'ctx>],
    name: &str,
) -> Result<Option<BasicValueEnum<'ctx>>, LlvmAdapterError> {
    let PreparedCallable {
        function,
        environment,
        function_type,
        returns_void,
        never_returns,
    } = prepared;
    let mut operands = environment
        .map(BasicMetadataValueEnum::from)
        .into_iter()
        .collect::<Vec<_>>();
    operands.extend(arguments.iter().copied().map(BasicMetadataValueEnum::from));
    let call_name = if *returns_void { "" } else { name };
    let call = builder.build_indirect_call(*function_type, *function, &operands, call_name)?;
    if *never_returns {
        mark_call_noreturn(call, *function_type);
    }
    Ok(match call.try_as_basic_value() {
        ValueKind::Basic(value) => Some(value),
        ValueKind::Instruction(_) => None,
    })
}

pub(super) fn mark_call_noreturn(call: CallSiteValue<'_>, function_type: FunctionType<'_>) {
    let kind = Attribute::get_named_enum_kind_id("noreturn");
    if kind != 0 {
        call.add_attribute(
            AttributeLoc::Function,
            function_type.get_context().create_enum_attribute(kind, 0),
        );
    }
}

pub(crate) mod utf8 {
    //! Shared strict UTF-8 scanner for argv preflight and standard text decoding.
    use super::super::LlvmAdapterError;
    use inkwell::{
        AddressSpace, IntPredicate,
        context::Context,
        module::{Linkage, Module as LlvmModule},
        values::{FunctionValue, IntValue},
    };

    /// Return target-usize MAX for valid input, otherwise the first invalid sequence start.
    /// The caller provides a readable byte range; a zero length never dereferences its pointer.
    pub(crate) fn define_error_offset<'ctx>(
        context: &'ctx Context,
        module: &LlvmModule<'ctx>,
        size: inkwell::types::IntType<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        if let Some(function) = module.get_function("koven.utf8.error_offset") {
            return Ok(function);
        }
        let pointer = context.ptr_type(AddressSpace::default());
        let function = module.add_function(
            "koven.utf8.error_offset",
            size.fn_type(&[pointer.into(), size.into()], false),
            Some(Linkage::Internal),
        );
        let bytes = function
            .get_nth_param(0)
            .expect("bytes")
            .into_pointer_value();
        let length = function.get_nth_param(1).expect("length").into_int_value();
        let builder = context.create_builder();
        let entry = context.append_basic_block(function, "entry");
        let header = context.append_basic_block(function, "scan");
        let body = context.append_basic_block(function, "byte");
        let advance = context.append_basic_block(function, "advance");
        let invalid = context.append_basic_block(function, "invalid");
        let done = context.append_basic_block(function, "done");
        builder.position_at_end(entry);
        builder.build_unconditional_branch(header)?;
        builder.position_at_end(header);
        let index_phi = builder.build_phi(size, "index")?;
        let start_phi = builder.build_phi(size, "sequence.start")?;
        let remaining_phi = builder.build_phi(context.i8_type(), "remaining")?;
        let minimum_phi = builder.build_phi(context.i8_type(), "minimum")?;
        let maximum_phi = builder.build_phi(context.i8_type(), "maximum")?;
        let zero_size = size.const_zero();
        let zero8 = context.i8_type().const_zero();
        let min_cont = context.i8_type().const_int(0x80, false);
        let max_cont = context.i8_type().const_int(0xbf, false);
        index_phi.add_incoming(&[(&zero_size, entry)]);
        start_phi.add_incoming(&[(&zero_size, entry)]);
        remaining_phi.add_incoming(&[(&zero8, entry)]);
        minimum_phi.add_incoming(&[(&min_cont, entry)]);
        maximum_phi.add_incoming(&[(&max_cont, entry)]);
        let index = index_phi.as_basic_value().into_int_value();
        let start = start_phi.as_basic_value().into_int_value();
        let remaining = remaining_phi.as_basic_value().into_int_value();
        let minimum = minimum_phi.as_basic_value().into_int_value();
        let maximum = maximum_phi.as_basic_value().into_int_value();
        let remains = builder.build_int_compare(IntPredicate::ULT, index, length, "remains")?;
        builder.build_conditional_branch(remains, body, done)?;
        builder.position_at_end(done);
        let complete = builder.build_int_compare(IntPredicate::EQ, remaining, zero8, "complete")?;
        let result = builder
            .build_select(complete, size.const_all_ones(), start, "result")?
            .into_int_value();
        builder.build_return(Some(&result))?;

        builder.position_at_end(body);
        // SAFETY: body is reachable only for index < length.
        let address =
            unsafe { builder.build_in_bounds_gep(context.i8_type(), bytes, &[index], "address")? };
        let byte = builder
            .build_load(context.i8_type(), address, "byte")?
            .into_int_value();
        let continuing =
            builder.build_int_compare(IntPredicate::NE, remaining, zero8, "continuing")?;
        let at_least_min =
            builder.build_int_compare(IntPredicate::UGE, byte, minimum, "at_least_min")?;
        let at_most_max =
            builder.build_int_compare(IntPredicate::ULE, byte, maximum, "at_most_max")?;
        let valid_cont = builder.build_and(at_least_min, at_most_max, "valid_cont")?;
        let ascii = builder.build_int_compare(
            IntPredicate::ULT,
            byte,
            context.i8_type().const_int(0x80, false),
            "ascii",
        )?;
        let lead2 = int_range(&builder, byte, 0xc2, 0xdf, "lead2")?;
        let lead3 = int_range(&builder, byte, 0xe0, 0xef, "lead3")?;
        let lead4 = int_range(&builder, byte, 0xf0, 0xf4, "lead4")?;
        let valid_lead = builder.build_or(
            ascii,
            builder.build_or(lead2, builder.build_or(lead3, lead4, "lead34")?, "lead234")?,
            "valid_lead",
        )?;
        let valid = builder
            .build_select(continuing, valid_cont, valid_lead, "valid")?
            .into_int_value();
        builder.build_conditional_branch(valid, advance, invalid)?;
        builder.position_at_end(invalid);
        let error_start = builder
            .build_select(continuing, start, index, "error.start")?
            .into_int_value();
        builder.build_return(Some(&error_start))?;

        builder.position_at_end(advance);
        let continued_remaining = builder.build_int_sub(
            remaining,
            context.i8_type().const_int(1, false),
            "continued_remaining",
        )?;
        let lead2_remaining = builder
            .build_select(
                lead2,
                context.i8_type().const_int(1, false),
                zero8,
                "lead2.remaining",
            )?
            .into_int_value();
        let lead3_remaining = builder
            .build_select(
                lead3,
                context.i8_type().const_int(2, false),
                lead2_remaining,
                "lead3.remaining",
            )?
            .into_int_value();
        let fresh_remaining = builder
            .build_select(
                lead4,
                context.i8_type().const_int(3, false),
                lead3_remaining,
                "lead4.remaining",
            )?
            .into_int_value();
        let next_remaining = builder
            .build_select(
                continuing,
                continued_remaining,
                fresh_remaining,
                "next.remaining",
            )?
            .into_int_value();
        let e0 = builder.build_int_compare(
            IntPredicate::EQ,
            byte,
            context.i8_type().const_int(0xe0, false),
            "e0",
        )?;
        let ed = builder.build_int_compare(
            IntPredicate::EQ,
            byte,
            context.i8_type().const_int(0xed, false),
            "ed",
        )?;
        let f0 = builder.build_int_compare(
            IntPredicate::EQ,
            byte,
            context.i8_type().const_int(0xf0, false),
            "f0",
        )?;
        let f4 = builder.build_int_compare(
            IntPredicate::EQ,
            byte,
            context.i8_type().const_int(0xf4, false),
            "f4",
        )?;
        let f0_min = builder
            .build_select(
                f0,
                context.i8_type().const_int(0x90, false),
                min_cont,
                "f0.min",
            )?
            .into_int_value();
        let fresh_min = builder
            .build_select(
                e0,
                context.i8_type().const_int(0xa0, false),
                f0_min,
                "e0.min",
            )?
            .into_int_value();
        let f4_max = builder
            .build_select(
                f4,
                context.i8_type().const_int(0x8f, false),
                max_cont,
                "f4.max",
            )?
            .into_int_value();
        let fresh_max = builder
            .build_select(
                ed,
                context.i8_type().const_int(0x9f, false),
                f4_max,
                "ed.max",
            )?
            .into_int_value();
        let next_start = builder
            .build_select(continuing, start, index, "next.start")?
            .into_int_value();
        let next_index = builder.build_int_add(index, size.const_int(1, false), "next.index")?;
        builder.build_unconditional_branch(header)?;
        index_phi.add_incoming(&[(&next_index, advance)]);
        start_phi.add_incoming(&[(&next_start, advance)]);
        remaining_phi.add_incoming(&[(&next_remaining, advance)]);
        minimum_phi.add_incoming(&[(&fresh_min, advance)]);
        maximum_phi.add_incoming(&[(&fresh_max, advance)]);
        Ok(function)
    }

    fn int_range<'ctx>(
        builder: &inkwell::builder::Builder<'ctx>,
        value: IntValue<'ctx>,
        minimum: u64,
        maximum: u64,
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let ty = value.get_type();
        let lower = builder.build_int_compare(
            IntPredicate::UGE,
            value,
            ty.const_int(minimum, false),
            &format!("{name}.lower"),
        )?;
        let upper = builder.build_int_compare(
            IntPredicate::ULE,
            value,
            ty.const_int(maximum, false),
            &format!("{name}.upper"),
        )?;
        Ok(builder.build_and(lower, upper, name)?)
    }
}

pub(crate) mod debug {
    //! ADR-0011 的首个 DWARF source line 映射边界。

    use std::{cell::OnceCell, collections::BTreeMap};

    use inkwell::{
        builder::Builder,
        context::Context,
        debug_info::{
            AsDIScope, DIFile, DIFlags, DIFlagsConstants, DISubprogram, DIType, DWARFEmissionKind,
            DWARFSourceLanguage, DebugInfoBuilder, debug_metadata_version,
        },
        module::{FlagBehavior, Module as LlvmModule},
        values::{AsValueRef, FunctionValue, InstructionValue, PointerValue},
    };
    use lang_frontend::source::{SourceId, SourceMap};

    use crate::ssa::{
        debug_locals::DebugLocal,
        model::{Function, FunctionId, Module, Origin, SsaTypeId, SsaTypeKind},
    };

    use super::super::LlvmAdapterError;

    const DW_ATE_BOOLEAN: u32 = 0x02;
    const DW_ATE_FLOAT: u32 = 0x04;
    const DW_ATE_SIGNED: u32 = 0x05;
    const DW_ATE_UNSIGNED: u32 = 0x07;
    const DW_ATE_UTF: u32 = 0x10;
    const DW_OP_DEREF: i64 = 0x06;

    pub(crate) struct DebugPlan<'sources> {
        sources: &'sources SourceMap,
        primary_source: String,
        primary_file_name: String,
        source_files: BTreeMap<String, String>,
        has_debug_locals: bool,
    }

    impl<'sources> DebugPlan<'sources> {
        pub(crate) fn build(
            sources: &'sources SourceMap,
            module: &Module,
            native_entry: FunctionId,
        ) -> Result<Self, LlvmAdapterError> {
            Self::build_with_root(
                sources,
                module,
                native_entry,
                "debug native entry function 不存在",
            )
        }

        pub(crate) fn build_for_library(
            sources: &'sources SourceMap,
            module: &Module,
            primary_export: FunctionId,
        ) -> Result<Self, LlvmAdapterError> {
            Self::build_with_root(
                sources,
                module,
                primary_export,
                "debug library primary export function 不存在",
            )
        }

        fn build_with_root(
            sources: &'sources SourceMap,
            module: &Module,
            root_function: FunctionId,
            missing_message: &str,
        ) -> Result<Self, LlvmAdapterError> {
            let entry = module
                .function(root_function)
                .ok_or_else(|| LlvmAdapterError::Debug(missing_message.to_owned()))?;
            let position = resolve_position(sources, &entry.origin)?;
            let primary_file_name = sources
                .source_file_name(position.source_id)
                .map_err(|error| LlvmAdapterError::Debug(error.to_string()))?
                .to_owned();
            let primary_source = position.source_name;
            let mut plan = Self {
                sources,
                primary_source,
                primary_file_name,
                source_files: BTreeMap::new(),
                has_debug_locals: false,
            };

            for function in &module.functions {
                plan.validate_origin(&function.origin)?;
                for local in &function.debug_locals {
                    plan.validate_origin(&local.origin)?;
                    for update in &local.updates {
                        plan.validate_origin(&update.origin)?;
                    }
                    plan.has_debug_locals = true;
                }
                for block in &function.blocks {
                    plan.validate_origin(&block.origin)?;
                    for entity in &block.parameters {
                        let entity = function.entity(*entity).ok_or_else(|| {
                            LlvmAdapterError::Debug(
                                "debug preflight 遇到未知 block parameter".to_owned(),
                            )
                        })?;
                        plan.validate_origin(&entity.origin)?;
                    }
                    for instruction in &block.instructions {
                        let instruction = function.instruction(*instruction).ok_or_else(|| {
                            LlvmAdapterError::Debug(
                                "debug preflight 遇到未知 instruction".to_owned(),
                            )
                        })?;
                        plan.validate_origin(&instruction.origin)?;
                        for result in &instruction.results {
                            let entity = function.entity(*result).ok_or_else(|| {
                                LlvmAdapterError::Debug(
                                    "debug preflight 遇到未知 instruction result".to_owned(),
                                )
                            })?;
                            plan.validate_origin(&entity.origin)?;
                        }
                    }
                    let terminator = block.terminator.as_ref().ok_or_else(|| {
                        LlvmAdapterError::Debug("debug preflight 遇到缺失 terminator".to_owned())
                    })?;
                    plan.validate_origin(&terminator.origin)?;
                }
            }
            Ok(plan)
        }

        fn validate_origin(&mut self, origin: &Origin) -> Result<(), LlvmAdapterError> {
            let position = resolve_position(self.sources, origin)?;
            let file_name = self
                .sources
                .source_file_name(position.source_id)
                .map_err(|error| LlvmAdapterError::Debug(error.to_string()))?;
            self.source_files
                .entry(position.source_name)
                .or_insert_with(|| file_name.to_owned());
            Ok(())
        }

        fn position(&self, origin: &Origin) -> Result<DebugPosition, LlvmAdapterError> {
            resolve_position(self.sources, origin)
        }

        #[cfg(test)]
        pub(crate) fn ordered_source_names(&self) -> Vec<&str> {
            self.source_files.keys().map(String::as_str).collect()
        }
    }

    pub(crate) struct DebugVarDecl<'a, 'ctx> {
        pub(crate) function: FunctionId,
        pub(crate) local: &'a DebugLocal,
        pub(crate) ssa_ty: SsaTypeId,
        pub(crate) is_pointer_value: bool,
        pub(crate) deref: bool,
        pub(crate) storage: PointerValue<'ctx>,
        pub(crate) before: InstructionValue<'ctx>,
    }

    pub(crate) struct DebugEmitter<'ctx, 'sources> {
        builder: DebugInfoBuilder<'ctx>,
        primary_file: DIFile<'ctx>,
        files: BTreeMap<String, DIFile<'ctx>>,
        subprograms: BTreeMap<FunctionId, DISubprogram<'ctx>>,
        plan: DebugPlan<'sources>,
        pointer_bits: u64,
        string_type: OnceCell<DIType<'ctx>>,
    }

    impl<'ctx, 'sources> DebugEmitter<'ctx, 'sources> {
        pub(crate) fn new(
            context: &'ctx Context,
            llvm: &LlvmModule<'ctx>,
            plan: DebugPlan<'sources>,
            pointer_bytes: u32,
        ) -> Self {
            let version = context
                .i32_type()
                .const_int(u64::from(debug_metadata_version()), false);
            llvm.add_basic_value_flag("Debug Info Version", FlagBehavior::Warning, version);
            let emission_kind = if plan.has_debug_locals {
                DWARFEmissionKind::Full
            } else {
                DWARFEmissionKind::LineTablesOnly
            };
            let (builder, compile_unit) = llvm.create_debug_info_builder(
                false,
                DWARFSourceLanguage::C,
                &plan.primary_file_name,
                "",
                "kovenc",
                false,
                "",
                0,
                "",
                emission_kind,
                0,
                false,
                false,
                "",
                "",
            );
            let primary_file = compile_unit.get_file();
            let mut files = BTreeMap::new();
            files.insert(plan.primary_source.clone(), primary_file);
            for (source_name, file_name) in &plan.source_files {
                if source_name != &plan.primary_source {
                    files.insert(source_name.clone(), builder.create_file(file_name, ""));
                }
            }
            Self {
                builder,
                primary_file,
                files,
                subprograms: BTreeMap::new(),
                plan,
                pointer_bits: u64::from(pointer_bytes) * 8,
                string_type: OnceCell::new(),
            }
        }

        pub(crate) fn attach_function(
            &mut self,
            function: &Function,
            llvm_function: FunctionValue<'ctx>,
        ) -> Result<(), LlvmAdapterError> {
            let position = self.plan.position(&function.origin)?;
            let file = self.file(&position.source_name)?;
            let subroutine = self
                .builder
                .create_subroutine_type(file, None, &[], DIFlags::ZERO);
            let subprogram = self.builder.create_function(
                file.as_debug_info_scope(),
                &function.name,
                llvm_function.get_name().to_str().ok(),
                file,
                position.line,
                subroutine,
                true,
                true,
                position.line,
                DIFlags::ZERO,
                false,
            );
            llvm_function.set_subprogram(subprogram);
            self.subprograms.insert(function.id, subprogram);
            Ok(())
        }

        pub(crate) fn set_location(
            &self,
            context: &'ctx Context,
            builder: &Builder<'ctx>,
            function: FunctionId,
            origin: &Origin,
        ) -> Result<(), LlvmAdapterError> {
            let position = self.plan.position(origin)?;
            let subprogram = self.subprograms.get(&function).copied().ok_or_else(|| {
                LlvmAdapterError::Debug("Koven function 缺少 debug subprogram".to_owned())
            })?;
            let location = self.builder.create_debug_location(
                context,
                position.line,
                position.column,
                subprogram.as_debug_info_scope(),
                None,
            );
            builder.set_current_debug_location(location);
            Ok(())
        }

        /// `  at <logical-path>:<line>:<column>\n` for the Guide v0.46 abort output.
        pub(crate) fn abort_location(&self, origin: &Origin) -> Result<String, LlvmAdapterError> {
            let position = self.plan.position(origin)?;
            Ok(format!(
                "  at {}:{}:{}\n",
                position.source_name, position.line, position.column
            ))
        }

        /// 为基础标量、`String` 或指针类型的源码参数/局部变量发射 `DILocalVariable` 与 `LLVMDIBuilderInsertDeclareRecordBefore`。
        pub(crate) fn declare_variable_before(
            &self,
            context: &'ctx Context,
            module: &Module,
            decl: DebugVarDecl<'_, 'ctx>,
        ) -> Result<(), LlvmAdapterError> {
            let Some(di_type) =
                self.di_type_for_ssa(context, module, decl.ssa_ty, decl.is_pointer_value)?
            else {
                return Ok(());
            };
            let position = self.plan.position(&decl.local.origin)?;
            let file = self.file(&position.source_name)?;
            let subprogram = self
                .subprograms
                .get(&decl.function)
                .copied()
                .ok_or_else(|| {
                    LlvmAdapterError::Debug("Koven function 缺少 debug subprogram".to_owned())
                })?;
            let scope = subprogram.as_debug_info_scope();
            let di_var = match decl.local.arg_index {
                Some(arg_no) => self.builder.create_parameter_variable(
                    scope,
                    &decl.local.name,
                    arg_no,
                    file,
                    position.line,
                    di_type,
                    true,
                    DIFlags::ZERO,
                ),
                None => self.builder.create_auto_variable(
                    scope,
                    &decl.local.name,
                    file,
                    position.line,
                    di_type,
                    true,
                    DIFlags::ZERO,
                    0,
                ),
            };
            let location = self.builder.create_debug_location(
                context,
                position.line,
                position.column,
                scope,
                None,
            );
            let expr = if decl.deref {
                self.builder.create_expression(vec![DW_OP_DEREF])
            } else {
                self.builder.create_expression(Vec::new())
            };
            unsafe extern "C" {
                fn LLVMDIBuilderInsertDeclareRecordBefore(
                    builder: *mut std::ffi::c_void,
                    storage: *mut std::ffi::c_void,
                    var_info: *mut std::ffi::c_void,
                    expr: *mut std::ffi::c_void,
                    debug_loc: *mut std::ffi::c_void,
                    instr: *mut std::ffi::c_void,
                ) -> *mut std::ffi::c_void;
            }
            // SAFETY: `self.builder`, `decl.storage`, `di_var`, `expr`, `location`, and `decl.before`
            // are valid non-null LLVM 21 handles from the same `Context`/`Module` under LLVM 21's
            // default NewDbgInfoFormat; ignoring the returned `LLVMDbgRecordRef` avoids Inkwell
            // 0.11's invalid cast of `LLVMDbgRecordRef` to `LLVMValueRef`.
            unsafe {
                let _ = LLVMDIBuilderInsertDeclareRecordBefore(
                    self.builder.as_mut_ptr().cast(),
                    decl.storage.as_value_ref().cast(),
                    di_var.as_mut_ptr().cast(),
                    expr.as_mut_ptr().cast(),
                    location.as_mut_ptr().cast(),
                    decl.before.as_value_ref().cast(),
                );
            }
            Ok(())
        }

        pub(crate) fn supports_debug_type(module: &Module, ssa_ty: SsaTypeId) -> bool {
            matches!(
                module.type_kind(ssa_ty),
                Some(
                    SsaTypeKind::Boolean
                        | SsaTypeKind::Char
                        | SsaTypeKind::Integer { .. }
                        | SsaTypeKind::Float32
                        | SsaTypeKind::Float64
                        | SsaTypeKind::StringOwner
                )
            )
        }

        fn opaque_pointer_di_type(&self) -> Result<DIType<'ctx>, LlvmAdapterError> {
            unsafe extern "C" {
                fn LLVMDIBuilderCreatePointerType(
                    builder: *mut std::ffi::c_void,
                    pointee_ty: *mut std::ffi::c_void,
                    size_in_bits: u64,
                    align_in_bits: u32,
                    address_space: std::ffi::c_uint,
                    name: *const std::ffi::c_char,
                    name_len: usize,
                ) -> *mut std::ffi::c_void;
            }
            let align_bits = u32::try_from(self.pointer_bits).unwrap_or(64);
            let name = "ptr";
            // SAFETY: `self.builder` is a valid LLVM DIBuilder for the module; passing null
            // `pointee_ty` emits an opaque DWARF pointer (`void *`) so non-NUL-terminated byte
            // slices are not printed past their length as C strings.
            let raw = unsafe {
                LLVMDIBuilderCreatePointerType(
                    self.builder.as_mut_ptr().cast(),
                    std::ptr::null_mut(),
                    self.pointer_bits,
                    align_bits,
                    0,
                    name.as_ptr().cast(),
                    name.len(),
                )
            };
            if raw.is_null() {
                return Err(LlvmAdapterError::Debug(
                    "创建 DWARF opaque pointer 类型失败".to_owned(),
                ));
            }
            // SAFETY: `raw` is a non-null `LLVMMetadataRef` (`DIDerivedType`) owned by LLVM
            // context/DIBuilder for `'ctx`, and `DIType<'ctx>` is a `NonNull` wrapper around it.
            let ty = unsafe { std::mem::transmute::<*mut std::ffi::c_void, DIType<'ctx>>(raw) };
            Ok(ty)
        }

        fn string_debug_type(
            &self,
            context: &'ctx Context,
        ) -> Result<DIType<'ctx>, LlvmAdapterError> {
            if let Some(&cached) = self.string_type.get() {
                return Ok(cached);
            }
            let ptr_bits = self.pointer_bits;
            let align_bits = u32::try_from(ptr_bits).unwrap_or(64);
            let usize_name = if ptr_bits == 32 { "UInt" } else { "ULong" };
            let usize_ty = self
                .builder
                .create_basic_type(usize_name, ptr_bits, DW_ATE_UNSIGNED, DIFlags::ZERO)
                .map_err(|error| LlvmAdapterError::Debug(error.to_string()))?
                .as_type();
            let bytes_ptr_ty = self.opaque_pointer_di_type()?;
            // SAFETY: `self.builder` and `context` belong to the same LLVM module/context, and
            // each placeholder is replaced immediately below before `finalize()`.
            let placeholders = unsafe {
                [
                    self.builder.create_placeholder_derived_type(context),
                    self.builder.create_placeholder_derived_type(context),
                    self.builder.create_placeholder_derived_type(context),
                ]
            };
            let placeholder_types = [
                placeholders[0].as_type(),
                placeholders[1].as_type(),
                placeholders[2].as_type(),
            ];
            let struct_ty = self.builder.create_struct_type(
                self.primary_file.as_debug_info_scope(),
                "String",
                self.primary_file,
                0,
                ptr_bits * 3,
                align_bits,
                DIFlags::ZERO,
                None,
                &placeholder_types,
                0,
                None,
                "koven.String",
            );
            let members = [
                ("bytes", bytes_ptr_ty, 0),
                ("length", usize_ty, ptr_bits),
                ("capacity", usize_ty, ptr_bits * 2),
            ];
            for (placeholder, (name, member_ty, offset)) in placeholders.into_iter().zip(members) {
                let member = self.builder.create_member_type(
                    struct_ty.as_debug_info_scope(),
                    name,
                    self.primary_file,
                    0,
                    ptr_bits,
                    align_bits,
                    offset,
                    DIFlags::ZERO,
                    member_ty,
                );
                // SAFETY: `placeholder` is an un-replaced temporary node created in `context`
                // above and `member` is its replacement `DIDerivedType` in the same struct scope.
                unsafe {
                    self.builder
                        .replace_placeholder_derived_type(placeholder, member);
                }
            }
            let ty = struct_ty.as_type();
            let _ = self.string_type.set(ty);
            Ok(ty)
        }

        fn di_type_for_ssa(
            &self,
            context: &'ctx Context,
            module: &Module,
            ssa_ty: SsaTypeId,
            is_pointer_value: bool,
        ) -> Result<Option<DIType<'ctx>>, LlvmAdapterError> {
            let make_basic = |name: &str, bits: u64, encoding: u32| {
                self.builder
                    .create_basic_type(name, bits, encoding, DIFlags::ZERO)
                    .map(|ty| Some(ty.as_type()))
                    .map_err(|error| LlvmAdapterError::Debug(error.to_string()))
            };
            match module.type_kind(ssa_ty) {
                Some(SsaTypeKind::Boolean) => make_basic("Boolean", 8, DW_ATE_BOOLEAN),
                Some(SsaTypeKind::Char) => make_basic("Char", 32, DW_ATE_UTF),
                Some(SsaTypeKind::Integer { bits, signed }) => {
                    let name = match (*bits, *signed) {
                        (8, true) => "Byte",
                        (16, true) => "Short",
                        (32, true) => "Int",
                        (64, true) => "Long",
                        (8, false) => "UByte",
                        (16, false) => "UShort",
                        (32, false) => "UInt",
                        (64, false) => "ULong",
                        _ => "Int",
                    };
                    let encoding = if *signed {
                        DW_ATE_SIGNED
                    } else {
                        DW_ATE_UNSIGNED
                    };
                    make_basic(name, u64::from(*bits), encoding)
                }
                Some(SsaTypeKind::Float32) => make_basic("Float", 32, DW_ATE_FLOAT),
                Some(SsaTypeKind::Float64) => make_basic("Double", 64, DW_ATE_FLOAT),
                Some(SsaTypeKind::StringOwner) => Ok(Some(self.string_debug_type(context)?)),
                Some(_) if is_pointer_value => Ok(Some(self.opaque_pointer_di_type()?)),
                _ => Ok(None),
            }
        }

        pub(crate) fn finalize(&self) {
            self.builder.finalize();
        }

        fn file(&self, source_name: &str) -> Result<DIFile<'ctx>, LlvmAdapterError> {
            self.files
                .get(source_name)
                .copied()
                .ok_or_else(|| LlvmAdapterError::Debug("origin source 缺少 DIFile".to_owned()))
        }
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    struct DebugPosition {
        source_id: SourceId,
        source_name: String,
        line: u32,
        column: u32,
    }

    fn resolve_position(
        sources: &SourceMap,
        origin: &Origin,
    ) -> Result<DebugPosition, LlvmAdapterError> {
        let span = origin.span();
        sources
            .slice(span)
            .map_err(|error| LlvmAdapterError::Debug(error.to_string()))?;
        let source_id = span.source_id();
        let source_name = sources
            .source_name(source_id)
            .map_err(|error| LlvmAdapterError::Debug(error.to_string()))?
            .to_owned();
        let position = sources
            .position(source_id, span.start())
            .map_err(|error| LlvmAdapterError::Debug(error.to_string()))?;
        let line = u32::try_from(position.line())
            .map_err(|_| LlvmAdapterError::Debug("DWARF line 超过 u32".to_owned()))?;
        let column = u32::try_from(position.column())
            .map_err(|_| LlvmAdapterError::Debug("DWARF column 超过 u32".to_owned()))?;
        Ok(DebugPosition {
            source_id,
            source_name,
            line,
            column,
        })
    }
}
