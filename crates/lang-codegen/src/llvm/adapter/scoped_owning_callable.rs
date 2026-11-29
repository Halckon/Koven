//! Materialize a verified scoped owning callable in the ordinary FunctionLowerer.
use super::*;
use inkwell::{AddressSpace, values::LLVMTailCallKind};

pub(super) struct PackedSlot<'ctx> {
    slot: ValueId,
    raw: PointerValue<'ctx>,
    value: StructValue<'ctx>,
    bytes: u64,
}

fn lifetime<'ctx>(
    context: &'ctx Context,
    llvm: &LlvmModule<'ctx>,
    builder: &Builder<'ctx>,
    start: bool,
    raw: PointerValue<'ctx>,
    bytes: u64,
) -> Result<(), LlvmAdapterError> {
    let name = if start {
        "llvm.lifetime.start"
    } else {
        "llvm.lifetime.end"
    };
    let intrinsic = Intrinsic::find(name)
        .and_then(|i| i.get_declaration(llvm, &[raw.get_type().into()]))
        .ok_or_else(|| unsupported("missing LLVM lifetime intrinsic"))?;
    builder.build_call(
        intrinsic,
        &[
            context.i64_type().const_int(bytes, false).into(),
            raw.into(),
        ],
        "",
    )?;
    Ok(())
}

impl<'ctx> FunctionLowerer<'ctx, '_, '_, '_, '_> {
    fn scoped_witness(
        &self,
        concrete: SsaTypeId,
    ) -> Result<(FunctionValue<'ctx>, FunctionValue<'ctx>), LlvmAdapterError> {
        let Some(crate::ssa::model::SsaTypeKind::ConcreteClosure { signature, .. }) =
            self.module.type_kind(concrete)
        else {
            return Err(unsupported(
                "scoped pack requires the exact concrete closure",
            ));
        };
        let invoke_name = format!("scoped.invoke.t{}", concrete.index());
        let dispose_name = format!("scoped.dispose.t{}", concrete.index());
        match (
            self.llvm.get_function(&invoke_name),
            self.llvm.get_function(&dispose_name),
        ) {
            (Some(invoke), Some(dispose)) => return Ok((invoke, dispose)),
            (None, None) => {}
            _ => return Err(unsupported("incomplete scoped invoke/dispose pair")),
        }
        let pointer = self.context.ptr_type(AddressSpace::default());
        let layout = self.dependencies.type_map.closure_layout(concrete)?;
        let abi = self.context.void_type().fn_type(&[pointer.into()], false);
        let invoke = self
            .llvm
            .add_function(&invoke_name, abi, Some(Linkage::Private));
        let dispose = self
            .llvm
            .add_function(&dispose_name, abi, Some(Linkage::Private));
        let builder = self.context.create_builder();

        builder.position_at_end(self.context.append_basic_block(invoke, "entry"));
        let raw = invoke.get_first_param().unwrap().into_pointer_value();
        let code = builder.build_struct_gep(layout.value, raw, 0, "slot.code")?;
        let code = builder
            .build_load(pointer, code, "thunk")?
            .into_pointer_value();
        let env = builder.build_struct_gep(layout.value, raw, 1, "slot.environment")?;
        let thunk = self
            .dependencies
            .type_map
            .callable_function_type(signature, true)?;
        builder
            .build_indirect_call(thunk, code, &[env.into()], "")?
            .set_tail_call_kind(LLVMTailCallKind::LLVMTailCallKindNoTail);
        builder.build_return(None)?;

        builder.position_at_end(self.context.append_basic_block(dispose, "entry"));
        let raw = dispose.get_first_param().unwrap().into_pointer_value();
        let stored = builder.build_load(layout.value, raw, "slot.payload")?;
        self.dependencies
            .runtime
            .emit_drop(&builder, concrete, stored)?;
        builder.build_return(None)?;
        Ok((invoke, dispose))
    }

    pub(super) fn lower_scoped_pack(
        &mut self,
        payload: ValueId,
        result: ValueId,
    ) -> Result<(), LlvmAdapterError> {
        let index = self
            .scoped_slots
            .iter()
            .position(Option::is_none)
            .ok_or_else(|| unsupported("more than two simultaneous scoped slots"))?;
        let concrete = value_type(self.function, payload)?;
        let layout = self.dependencies.type_map.closure_layout(concrete)?;
        let physical = self
            .dependencies
            .type_map
            .basic_type(value_type(self.function, result)?)?;
        let basic = self.struct_value(payload)?;
        if basic.get_type() != layout.value {
            return Err(unsupported("scoped payload layout mismatch"));
        }
        let (invoke, dispose) = self.scoped_witness(concrete)?;
        let raw = self.builder.build_alloca(layout.value, "scoped.raw")?;
        lifetime(
            self.context,
            self.llvm,
            &self.builder,
            true,
            raw,
            layout.abi_bytes,
        )?;
        self.builder.build_store(raw, basic)?;
        let mut descriptor = physical.into_struct_type().get_undef();
        for (index, pointer) in [
            raw,
            invoke.as_global_value().as_pointer_value(),
            dispose.as_global_value().as_pointer_value(),
        ]
        .into_iter()
        .enumerate()
        {
            descriptor = self
                .builder
                .build_insert_value(descriptor, pointer, index as u32, "scoped.pack")?
                .into_struct_value();
        }
        self.scoped_slots[index] = Some(PackedSlot {
            slot: result,
            raw,
            value: descriptor,
            bytes: layout.abi_bytes,
        });
        Ok(())
    }

    pub(super) fn lower_scoped_direct_call(
        &mut self,
        callee: FunctionId,
        arguments: &[EntityId],
        results: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        use crate::abi::{CallResult, CallSitePlan};

        let packed = std::mem::take(&mut self.scoped_slots);
        if packed[0].is_none() {
            return Err(unsupported("missing verified caller slot"));
        }
        let declaration = self
            .dependencies
            .functions
            .get(&callee)
            .ok_or_else(|| unsupported("scoped worker declaration missing"))?;
        let plan = CallSitePlan::direct(&declaration.abi, arguments, results)
            .map_err(super::call::call_abi_error)?;
        if !matches!(plan.result, CallResult::Void) {
            return Err(unsupported("scoped worker must return Unit"));
        }
        let operands = packed
            .each_ref()
            .map(|slot| slot.as_ref().map(|slot| (slot.slot, slot.value)));
        let arguments = self.lower_call_arguments(&plan, operands)?;
        self.builder
            .build_call(declaration.value, &arguments, "")?
            .set_tail_call_kind(LLVMTailCallKind::LLVMTailCallKindNoTail);
        for slot in packed.into_iter().rev().flatten() {
            lifetime(
                self.context,
                self.llvm,
                &self.builder,
                false,
                slot.raw,
                slot.bytes,
            )?;
        }
        Ok(())
    }

    pub(super) fn lower_scoped_worker_use(
        &mut self,
        owner: ValueId,
        dispose: bool,
    ) -> Result<(), LlvmAdapterError> {
        let descriptor = self.struct_value(owner)?;
        // Edge parameters already carry the descriptor through ordinary phis.
        // Read this instruction's actual SSA input, not a pointer cached at a
        // different use (which need not dominate this block).
        let raw = self
            .builder
            .build_extract_value(descriptor, 0, "selected.raw")?
            .into_pointer_value();
        let (index, name) = if dispose {
            (2, "selected.dispose")
        } else {
            (1, "selected.invoke")
        };
        let operation = self
            .builder
            .build_extract_value(descriptor, index, name)?
            .into_pointer_value();
        let abi = self.context.void_type().fn_type(
            &[self.context.ptr_type(AddressSpace::default()).into()],
            false,
        );
        self.builder
            .build_indirect_call(abi, operation, &[raw.into()], "")?
            .set_tail_call_kind(LLVMTailCallKind::LLVMTailCallKindNoTail);
        Ok(())
    }

    pub(super) fn is_scoped_owner(&self, value: ValueId) -> bool {
        crate::ssa::verify::scoped_owning_callable::is_carrier(
            self.module,
            self.function,
            EntityId::Value(value),
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::ssa::model::{
        ClosureCaptureMode, ClosureCaptureOperand, ClosureCaptureType, EntityId, EntityType,
        LoanKind, Module, Operation, Origin, Program, SsaTypeKind, TerminatorKind, ValueId,
    };
    use lang_frontend::source::SourceMap;

    /// A verifier-owned typed SSA fixture, not a claim about ordinary source admission.
    #[test]
    fn normal_llvm_adapter_retires_the_real_scoped_pack_and_rejects_unproved_effects() {
        let mut sources = SourceMap::default();
        let file = sources.add_source("scoped-backend.ko", "call").unwrap();
        let origin = Origin::Source(sources.span(file, 0, 4).unwrap());
        let mut program = Program::default();
        let module_id = program.add_module("scoped");
        let module: &mut Module = program.module_mut(module_id).unwrap();
        let string = module.intern_type(SsaTypeKind::StringOwner);
        let scoped = module.intern_type(SsaTypeKind::ScopedOwningCallable);
        let worker = module
            .add_function("worker", vec![], origin.clone())
            .unwrap();
        let caller = module
            .add_function("caller", vec![], origin.clone())
            .unwrap();
        let worker_body = module.function_mut(worker).unwrap();
        let block = worker_body
            .add_block(vec![EntityType::Value(scoped)], origin.clone())
            .unwrap();
        let EntityId::Value(owner) = worker_body.blocks[0].parameters[0] else {
            panic!("worker owner")
        };
        worker_body
            .append_instruction(
                block,
                Operation::CallableInvoke {
                    callable: owner,
                    arguments: vec![],
                },
                vec![],
                origin.clone(),
            )
            .unwrap();
        worker_body
            .append_instruction(block, Operation::Drop { owner }, vec![], origin.clone())
            .unwrap();
        worker_body
            .set_terminator(
                block,
                TerminatorKind::Return { values: vec![] },
                origin.clone(),
            )
            .unwrap();
        let caller_block = module
            .function_mut(caller)
            .unwrap()
            .add_block(vec![], origin.clone())
            .unwrap();

        let value_result = |results: Vec<EntityId>| -> ValueId {
            let [EntityId::Value(value)] = results.as_slice() else {
                panic!("one concrete value")
            };
            *value
        };
        let mut selected_thunk = None;
        for width in [1, 2] {
            let environment = module
                .add_aggregate_type(format!("Environment{width}"), vec![string; width])
                .unwrap();
            let closure = module
                .add_concrete_closure_type(
                    format!("Closure{width}"),
                    vec![],
                    vec![],
                    environment,
                    vec![
                        ClosureCaptureType {
                            ty: string,
                            mode: ClosureCaptureMode::Owned
                        };
                        width
                    ],
                )
                .unwrap();
            let thunk = module
                .add_function(format!("thunk{width}"), vec![], origin.clone())
                .unwrap();
            let body = module.function_mut(thunk).unwrap();
            let block = body
                .add_block(
                    vec![EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: environment,
                    }],
                    origin.clone(),
                )
                .unwrap();
            let EntityId::Loan(env) = body.blocks[0].parameters[0] else {
                panic!("shared environment")
            };
            let loan_results = body
                .append_instruction(
                    block,
                    Operation::SharedFieldLoan {
                        base: env,
                        field: 0,
                    },
                    vec![EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: string,
                    }],
                    origin.clone(),
                )
                .unwrap()
                .1;
            let [EntityId::Loan(loan)] = loan_results.as_slice() else {
                panic!("owned String capture loan")
            };
            body.append_instruction(
                block,
                Operation::PrintString { value: *loan },
                vec![],
                origin.clone(),
            )
            .unwrap();
            body.append_instruction(
                block,
                Operation::BorrowEnd { loan: *loan },
                vec![],
                origin.clone(),
            )
            .unwrap();
            body.set_terminator(
                block,
                TerminatorKind::Return { values: vec![] },
                origin.clone(),
            )
            .unwrap();
            selected_thunk = Some(thunk);

            let body = module.function_mut(caller).unwrap();
            let captures = (0..width)
                .map(|_| {
                    ClosureCaptureOperand::Owned(value_result(
                        body.append_instruction(
                            caller_block,
                            Operation::StringLiteral {
                                string,
                                bytes: b"test".to_vec(),
                            },
                            vec![EntityType::Value(string)],
                            origin.clone(),
                        )
                        .unwrap()
                        .1,
                    ))
                })
                .collect();
            let payload = value_result(
                body.append_instruction(
                    caller_block,
                    Operation::ClosureConstruct {
                        closure,
                        thunk,
                        captures,
                    },
                    vec![EntityType::Value(closure)],
                    origin.clone(),
                )
                .unwrap()
                .1,
            );
            let carrier = value_result(
                body.append_instruction(
                    caller_block,
                    Operation::PackScopedOwningCallable { payload },
                    vec![EntityType::Value(scoped)],
                    origin.clone(),
                )
                .unwrap()
                .1,
            );
            body.append_instruction(
                caller_block,
                Operation::DirectCall {
                    callee: worker,
                    receiver: None,
                    arguments: vec![EntityId::Value(carrier)],
                },
                vec![],
                origin.clone(),
            )
            .unwrap();
        }
        module
            .function_mut(caller)
            .unwrap()
            .set_terminator(
                caller_block,
                TerminatorKind::Return { values: vec![] },
                origin.clone(),
            )
            .unwrap();

        let ir = crate::llvm::render_verified_program(&program).expect("actual ordinary emitter");
        assert_eq!(ir.matches("notail call void @f0.worker").count(), 2, "{ir}");
        let raws: Vec<_> = ir
            .lines()
            .filter_map(|line| line.trim().split_once(" = extractvalue "))
            .filter(|(name, _)| name.starts_with("%selected.raw"))
            .collect();
        let [(invoke_raw, invoke_input), (dispose_raw, dispose_input)] = raws.as_slice() else {
            panic!("expected both raw selections: {ir}");
        };
        assert_eq!(invoke_input, dispose_input, "{ir}");
        assert!(
            ir.contains(&format!("%selected.invoke(ptr {invoke_raw})")),
            "{ir}"
        );
        assert!(
            ir.contains(&format!("%selected.dispose(ptr {dispose_raw})")),
            "{ir}"
        );
        assert_eq!(
            ir.matches("call void @llvm.lifetime.start").count(),
            2,
            "{ir}"
        );
        assert_eq!(
            ir.matches("call void @llvm.lifetime.end").count(),
            2,
            "{ir}"
        );

        let selected = program
            .module_mut(module_id)
            .unwrap()
            .function_mut(selected_thunk.unwrap())
            .unwrap();
        let block = selected.entry_block().unwrap();
        let terminator = selected.blocks[block.index()].terminator.take().unwrap();
        selected
            .append_instruction(
                block,
                Operation::DirectCall {
                    callee: caller,
                    receiver: None,
                    arguments: vec![],
                },
                vec![],
                origin,
            )
            .unwrap();
        selected.blocks[block.index()].terminator = Some(terminator);
        crate::ssa::verify::verify_program(&program)
            .expect("typed SSA remains well-formed, effect is not proved");
        let error = crate::llvm::render_verified_program(&program).unwrap_err();
        assert!(
            matches!(&error, crate::llvm::LlvmAdapterError::Unsupported(message) if message.contains("UncertifiedThunk")),
            "{error:?}"
        );
    }
}
