//! LLVM `DILocalVariable` + `LLVMDIBuilderInsertDeclareRecordBefore` 发射（SPEC-0527）。

use inkwell::values::{
    BasicValue, BasicValueEnum, InstructionOpcode, InstructionValue, PointerValue,
};

use super::{FunctionLowerer, LlvmAdapterError};
use crate::{
    llvm::debug::{DebugEmitter, DebugVarDecl},
    ssa::{
        debug_locals::DebugLocalUpdate,
        model::{BlockId, EntityId, EntityType, InstructionId, Origin},
    },
};

fn first_non_phi_after<'ctx>(inst: InstructionValue<'ctx>) -> Option<InstructionValue<'ctx>> {
    if inst.get_opcode() == InstructionOpcode::Phi {
        let mut cursor = inst.get_next_instruction();
        while let Some(current) = cursor {
            if current.get_opcode() != InstructionOpcode::Phi {
                return Some(current);
            }
            cursor = current.get_next_instruction();
        }
        None
    } else {
        inst.get_next_instruction()
    }
}

fn first_non_phi_in_block<'ctx>(
    block: inkwell::basic_block::BasicBlock<'ctx>,
) -> Option<InstructionValue<'ctx>> {
    let mut cursor = block.get_first_instruction();
    while let Some(current) = cursor {
        if current.get_opcode() != InstructionOpcode::Phi {
            return Some(current);
        }
        cursor = current.get_next_instruction();
    }
    None
}

fn block_entry_anchor<'ctx>(
    entry_first_inst: InstructionValue<'ctx>,
    block: inkwell::basic_block::BasicBlock<'ctx>,
) -> Option<InstructionValue<'ctx>> {
    if entry_first_inst.get_parent() == Some(block) {
        Some(entry_first_inst)
    } else {
        first_non_phi_in_block(block)
    }
}

struct PendingDebugStore<'ctx> {
    alloca: PointerValue<'ctx>,
    value: BasicValueEnum<'ctx>,
    insert_before: InstructionValue<'ctx>,
    origin: Origin,
}

impl<'ctx> FunctionLowerer<'ctx, '_, '_, '_, '_> {
    fn resolve_debug_store(
        &self,
        alloca: PointerValue<'ctx>,
        entity: EntityId,
        block: Option<BlockId>,
        after_instruction: Option<InstructionId>,
        origin: &Origin,
        entry_first_inst: InstructionValue<'ctx>,
    ) -> Option<PendingDebugStore<'ctx>> {
        let EntityId::Value(val_id) = entity else {
            return None;
        };
        let &llvm_val = self.values.get(&val_id)?;
        let insert_before = if let Some(inst_id) = after_instruction
            && let Some(&(end_block, end_inst)) = self.instruction_ends.get(&inst_id)
        {
            match end_inst {
                Some(inst) => first_non_phi_after(inst),
                None => block_entry_anchor(entry_first_inst, end_block),
            }
        } else if let Some(block_id) = block
            && let Some(&llvm_block) = self.blocks.get(&block_id)
        {
            block_entry_anchor(entry_first_inst, llvm_block)
        } else if let Some(def_inst) = llvm_val.as_instruction_value() {
            first_non_phi_after(def_inst)
        } else {
            Some(entry_first_inst)
        }?;
        Some(PendingDebugStore {
            alloca,
            value: llvm_val,
            insert_before,
            origin: origin.clone(),
        })
    }

    pub(super) fn emit_debug_locals(&mut self) -> Result<(), LlvmAdapterError> {
        let Some(debug) = self.dependencies.debug else {
            return Ok(());
        };
        if self.function.debug_locals.is_empty() {
            return Ok(());
        }
        let Some(entry_block) = self.llvm_function.get_first_basic_block() else {
            return Ok(());
        };
        let Some(first_inst) = entry_block.get_first_instruction() else {
            return Ok(());
        };
        // 先基于原始指令图解析全部 store 锚点再按声明顺序插入，避免后续变量插入到更早变量的 store 之前。
        let mut pending_stores = Vec::new();
        for local in &self.function.debug_locals {
            let Some(entity_data) = self.function.entity(local.entity) else {
                continue;
            };
            match (local.entity, entity_data.ty) {
                (EntityId::Value(val_id), EntityType::Value(ssa_ty)) => {
                    let Some(&llvm_val) = self.values.get(&val_id) else {
                        continue;
                    };
                    let is_ptr = llvm_val.is_pointer_value();
                    if !DebugEmitter::supports_debug_type(self.module, ssa_ty) && !is_ptr {
                        continue;
                    }
                    self.builder.unset_current_debug_location();
                    self.builder.position_before(&first_inst);
                    let alloca = self
                        .builder
                        .build_alloca(llvm_val.get_type(), &format!("dbg.{}", local.name))?;
                    debug.declare_variable_before(
                        self.context,
                        self.module,
                        DebugVarDecl {
                            function: self.function.id,
                            local,
                            ssa_ty,
                            is_pointer_value: is_ptr,
                            deref: false,
                            storage: alloca,
                            before: first_inst,
                        },
                    )?;
                    if local.updates.is_empty() {
                        if let Some(store) = self.resolve_debug_store(
                            alloca,
                            local.entity,
                            None,
                            None,
                            &local.origin,
                            first_inst,
                        ) {
                            pending_stores.push(store);
                        }
                    } else {
                        for DebugLocalUpdate {
                            entity,
                            block,
                            after_instruction,
                            origin,
                        } in &local.updates
                        {
                            if let Some(store) = self.resolve_debug_store(
                                alloca,
                                *entity,
                                *block,
                                *after_instruction,
                                origin,
                                first_inst,
                            ) {
                                pending_stores.push(store);
                            }
                        }
                    }
                }
                (EntityId::Loan(loan_id), EntityType::Loan { target, .. }) => {
                    if !DebugEmitter::supports_debug_type(self.module, target) {
                        continue;
                    }
                    let Some(&ptr) = self.loans.get(&loan_id) else {
                        continue;
                    };
                    self.builder.unset_current_debug_location();
                    self.builder.position_before(&first_inst);
                    let alloca = self
                        .builder
                        .build_alloca(ptr.get_type(), &format!("dbg.{}", local.name))?;
                    debug.declare_variable_before(
                        self.context,
                        self.module,
                        DebugVarDecl {
                            function: self.function.id,
                            local,
                            ssa_ty: target,
                            is_pointer_value: false,
                            deref: true,
                            storage: alloca,
                            before: first_inst,
                        },
                    )?;
                    let insert_before = match ptr.as_instruction_value() {
                        Some(def_inst) => first_non_phi_after(def_inst),
                        None => Some(first_inst),
                    };
                    if let Some(insert_before) = insert_before {
                        pending_stores.push(PendingDebugStore {
                            alloca,
                            value: ptr.as_basic_value_enum(),
                            insert_before,
                            origin: local.origin.clone(),
                        });
                    }
                }
                _ => {}
            }
        }
        for store in pending_stores {
            self.builder.position_before(&store.insert_before);
            self.set_debug_location(&store.origin)?;
            self.builder.build_store(store.alloca, store.value)?;
        }
        self.builder.unset_current_debug_location();
        Ok(())
    }
}
