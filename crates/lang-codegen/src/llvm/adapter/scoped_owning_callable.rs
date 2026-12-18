//! Materialize a verified scoped owning callable in the ordinary FunctionLowerer.
use super::*;
use crate::ssa::model::ScopedOwningBody;
use inkwell::{AddressSpace, values::LLVMTailCallKind};

pub(super) struct PackedSlot<'ctx> {
    slot: ValueId,
    raw: PointerValue<'ctx>,
    value: StructValue<'ctx>,
    bytes: u64,
}

/// The verified replacement form has one local concrete producer, while its
/// incoming descriptor still refers to a distinct caller-owned stack slot.
#[derive(Clone, Copy)]
pub(super) struct LocalSlot<'ctx> {
    result: ValueId,
    payload: ValueId,
    raw: PointerValue<'ctx>,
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
    pub(super) fn prepare_scoped_local_backing(&mut self) -> Result<(), LlvmAdapterError> {
        use crate::ssa::model::SsaTypeKind;

        let rhs = if let [
            ParamAbi::Value { ty: list, .. },
            ParamAbi::ScopedOwner { .. },
            ParamAbi::LoanAddress { entity: flag },
        ] = self.abi.parameters.as_slice()
        {
            if !matches!(self.module.type_kind(*list),
                Some(SsaTypeKind::SequentialContainer { kind: crate::ssa::model::SequentialContainerKind::List, element })
                    if self.module.type_kind(*element) == Some(&SsaTypeKind::Integer { bits: 32, signed: true }))
                || !matches!(self.function.entity(EntityId::Loan(*flag)).map(|entity| entity.ty),
                    Some(EntityType::Loan { kind: crate::ssa::model::LoanKind::Shared, target })
                        if self.module.type_kind(target) == Some(&SsaTypeKind::Boolean))
            {
                return Err(unsupported("invalid scoped RHS worker signature"));
            }
            true
        } else {
            false
        };
        if !rhs {
            if !matches!(
                self.abi.parameters.as_slice(),
                [ParamAbi::ScopedOwner { .. }, ParamAbi::LoanAddress { .. }]
            ) {
                return Ok(());
            }
            let mut captures = self.function.instructions.iter().filter_map(|inst| {
                if let Operation::WrapScopedOwningCallable {
                    body: ScopedOwningBody::Capture { inner },
                } = inst.operation
                {
                    Some((inst, inner))
                } else {
                    None
                }
            });
            let Some((inst, inner)) = captures.next() else {
                // The existing invariant worker has identical formal slots but no wrapper.
                return Ok(());
            };
            if captures.next().is_some() {
                return Err(unsupported("multiple local scoped outer fields"));
            }
            let [EntityId::Value(result)] = inst.results.as_slice() else {
                return Err(unsupported("invalid scoped outer descriptor result"));
            };
            let carrier = self
                .dependencies
                .type_map
                .basic_type(value_type(self.function, inner)?)?;
            let structure = self.context.struct_type(&[carrier], false);
            let data_layout = self.llvm.get_data_layout();
            let target = inkwell::targets::TargetData::create(
                data_layout
                    .as_str()
                    .to_str()
                    .map_err(|_| unsupported("missing scoped outer target layout"))?,
            );
            let bytes = target.get_abi_size(&structure);
            let raw = self.entry_alloca(structure.into(), "scoped.nested.raw")?;
            lifetime(self.context, self.llvm, &self.builder, true, raw, bytes)?;
            self.scoped_nested = Some(LocalSlot {
                result: *result,
                payload: inner,
                raw,
                bytes,
            });
        }
        // A sealed RHS or nested worker has one concrete local formation.
        // Verification independently seals its actual branch and local lifetime.
        let mut packs = self.function.instructions.iter().filter_map(|inst| {
            if let Operation::PackScopedOwningCallable { payload } = inst.operation {
                Some((inst, payload))
            } else {
                None
            }
        });
        let Some((inst, payload)) = packs.next() else {
            return Err(unsupported("missing scoped local formation"));
        };
        let [EntityId::Value(result)] = inst.results.as_slice() else {
            return Err(unsupported("invalid scoped RHS formation result"));
        };
        if packs.next().is_some() {
            return Err(unsupported(
                "scoped RHS requires exactly one local formation",
            ));
        }
        let layout = self
            .dependencies
            .type_map
            .closure_layout(value_type(self.function, payload)?)?;
        let raw = self.entry_alloca(layout.value.into(), "scoped.local.raw")?;
        // Start an empty slot for this worker execution; only the true edge
        // constructs or disposes its contents. Ending this storage lifetime
        // on return never ends the caller's independent raw backing.
        lifetime(
            self.context,
            self.llvm,
            &self.builder,
            true,
            raw,
            layout.abi_bytes,
        )?;
        self.scoped_local = Some(LocalSlot {
            result: *result,
            payload,
            raw,
            bytes: layout.abi_bytes,
        });
        Ok(())
    }

    pub(super) fn end_scoped_local_backing(&self) -> Result<(), LlvmAdapterError> {
        for local in [self.scoped_local, self.scoped_nested]
            .into_iter()
            .flatten()
        {
            lifetime(
                self.context,
                self.llvm,
                &self.builder,
                false,
                local.raw,
                local.bytes,
            )?;
        }
        Ok(())
    }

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
        let (raw, external) = if let Some(local) = self.scoped_local {
            if (local.payload, local.result, local.bytes) != (payload, result, layout.abi_bytes)
                || self.values.contains_key(&result)
            {
                return Err(unsupported("invalid scoped RHS local formation identity"));
            }
            (local.raw, None)
        } else {
            let index = self
                .scoped_slots
                .iter()
                .position(Option::is_none)
                .ok_or_else(|| unsupported("more than two simultaneous scoped slots"))?;
            let raw = self.entry_alloca(layout.value.into(), "scoped.raw")?;
            lifetime(
                self.context,
                self.llvm,
                &self.builder,
                true,
                raw,
                layout.abi_bytes,
            )?;
            (raw, Some(index))
        };
        self.builder.build_store(raw, basic)?;
        let descriptor =
            self.scoped_descriptor(physical.into_struct_type(), raw, invoke, dispose)?;
        if let Some(index) = external {
            self.scoped_slots[index] = Some(PackedSlot {
                slot: result,
                raw,
                value: descriptor,
                bytes: layout.abi_bytes,
            });
        } else {
            self.values.insert(result, descriptor.into());
        }
        Ok(())
    }

    fn scoped_descriptor(
        &self,
        physical: inkwell::types::StructType<'ctx>,
        raw: PointerValue<'ctx>,
        invoke: FunctionValue<'ctx>,
        dispose: FunctionValue<'ctx>,
    ) -> Result<StructValue<'ctx>, LlvmAdapterError> {
        let mut descriptor = physical.get_undef();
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
        Ok(descriptor)
    }

    pub(super) fn lower_scoped_wrap(
        &mut self,
        body: ScopedOwningBody,
        result: ValueId,
    ) -> Result<(), LlvmAdapterError> {
        let local = self
            .scoped_nested
            .ok_or_else(|| unsupported("unsealed scoped wrapper"))?;
        let physical = self
            .dependencies
            .type_map
            .basic_type(value_type(self.function, result)?)?
            .into_struct_type();
        let (raw, compound) = match body {
            ScopedOwningBody::Empty { callable } => (self.pointer_value(callable)?, false),
            ScopedOwningBody::Capture { inner } => {
                if (local.payload, local.result) != (inner, result) {
                    return Err(unsupported("mismatched scoped outer field"));
                }
                let inner = self.struct_value(inner)?;
                if inner.get_type() != physical {
                    return Err(unsupported("invalid scoped inner descriptor layout"));
                }
                let outer = self.context.struct_type(&[physical.into()], false);
                let field =
                    self.builder
                        .build_struct_gep(outer, local.raw, 0, "scoped.nested.field")?;
                self.builder.build_store(field, inner)?;
                (local.raw, true)
            }
        };
        let invoke = self.scoped_wrap_witness(physical, compound, false)?;
        let dispose = self.scoped_wrap_witness(physical, compound, true)?;
        let descriptor = self.scoped_descriptor(physical, raw, invoke, dispose)?;
        self.values.insert(result, descriptor.into());
        Ok(())
    }

    /// Only the single verified nested field has this ABI. No source type
    /// can name the enclosing storage, erase into it, or project it.
    fn scoped_wrap_witness(
        &self,
        carrier: inkwell::types::StructType<'ctx>,
        compound: bool,
        dispose: bool,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let name = match (compound, dispose) {
            (false, false) => "scoped.empty.invoke",
            (false, true) => "scoped.empty.dispose",
            (true, false) => "scoped.nested.invoke",
            (true, true) => "scoped.nested.dispose",
        };
        if let Some(witness) = self.llvm.get_function(name) {
            return Ok(witness);
        }
        let pointer = self.context.ptr_type(AddressSpace::default());
        let abi = self.context.void_type().fn_type(&[pointer.into()], false);
        let witness = self.llvm.add_function(name, abi, Some(Linkage::Private));
        let builder = self.context.create_builder();
        builder.position_at_end(self.context.append_basic_block(witness, "entry"));
        let raw = witness
            .get_first_param()
            .ok_or_else(|| unsupported("missing scoped wrapper backing"))?
            .into_pointer_value();
        if compound {
            let outer = self.context.struct_type(&[carrier.into()], false);
            let field = builder.build_struct_gep(outer, raw, 0, "selected.child.field")?;
            let child = builder
                .build_load(carrier, field, "selected.child")?
                .into_struct_value();
            let child_raw = builder
                .build_extract_value(child, 0, "selected.child.raw")?
                .into_pointer_value();
            let callable = builder
                .build_extract_value(child, if dispose { 2 } else { 1 }, "selected.child.action")?
                .into_pointer_value();
            builder
                .build_indirect_call(abi, callable, &[child_raw.into()], "")?
                .set_tail_call_kind(LLVMTailCallKind::LLVMTailCallKindNoTail);
        } else if !dispose {
            let thin = self.context.void_type().fn_type(&[], false);
            builder
                .build_indirect_call(thin, raw, &[], "")?
                .set_tail_call_kind(LLVMTailCallKind::LLVMTailCallKindNoTail);
        }
        builder.build_return(None)?;
        Ok(witness)
    }

    pub(super) fn lower_scoped_direct_call(
        &mut self,
        callee: FunctionId,
        arguments: &[EntityId],
        results: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        let packed = std::mem::take(&mut self.scoped_slots);
        if packed[0].is_none() {
            let owner = crate::ssa::verify::scoped_owning_callable::checked_copy_relay_operand(
                self.module,
                self.function,
                callee,
                arguments,
            )
            .ok_or_else(|| unsupported("missing verified caller slot"))?;
            if packed[1].is_some() {
                return Err(unsupported("mixed fresh and forwarded scoped slots"));
            }
            let selected = self.struct_value(owner)?;
            // The original caller still owns the only raw backing lifetime.
            // Reuse this exact descriptor without new storage or retirement.
            return self.emit_scoped_unit_call(
                callee,
                arguments,
                results,
                [Some((owner, selected)), None],
            );
        }
        let operands = packed
            .each_ref()
            .map(|slot| slot.as_ref().map(|slot| (slot.slot, slot.value)));
        self.emit_scoped_unit_call(callee, arguments, results, operands)?;
        // Only this pack-owning edge has local lifetime tokens. Descriptor
        // transport itself never acquires permission to end that raw backing.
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

    /// Emit just the existing authenticated ABI edge, without retiring storage.
    /// The operands still have to match the exact SSA owner and callee formal
    /// in `lower_call_arguments`; this does not authorize an incoming relay.
    fn emit_scoped_unit_call(
        &self,
        callee: FunctionId,
        arguments: &[EntityId],
        results: &[ValueId],
        operands: [Option<(ValueId, StructValue<'ctx>)>; 2],
    ) -> Result<(), LlvmAdapterError> {
        use crate::abi::{CallResult, CallSitePlan};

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
        let arguments = self.lower_call_arguments(&plan, operands)?;
        self.builder
            .build_call(declaration.value, &arguments, "")?
            .set_tail_call_kind(LLVMTailCallKind::LLVMTailCallKindNoTail);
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
        // The two caller-owned raw slots each stay alive until the actual
        // non-tail worker call returns. The worker's invoke/drop never owns
        // those lifetime tokens.
        let lifecycle: Vec<_> = ir
            .lines()
            .filter(|line| {
                line.contains("call void @llvm.lifetime.start")
                    || line.contains("notail call void @f0.worker")
                    || line.contains("call void @llvm.lifetime.end")
            })
            .collect();
        let [
            first_start,
            first_call,
            first_end,
            second_start,
            second_call,
            second_end,
        ] = lifecycle.as_slice()
        else {
            panic!("expected two independent caller lifetimes: {ir}");
        };
        for (start, call, end) in [
            (first_start, first_call, first_end),
            (second_start, second_call, second_end),
        ] {
            assert!(start.contains("@llvm.lifetime.start"), "{ir}");
            assert!(call.contains("notail call void @f0.worker"), "{ir}");
            assert!(end.contains("@llvm.lifetime.end"), "{ir}");
            assert_eq!(
                start.split_once("@llvm.lifetime.start").unwrap().1,
                end.split_once("@llvm.lifetime.end").unwrap().1,
                "{ir}"
            );
        }
        assert_ne!(first_start, second_start, "{ir}");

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
