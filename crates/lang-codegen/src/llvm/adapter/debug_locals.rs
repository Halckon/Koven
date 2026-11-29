//! LLVM `DILocalVariable` + `llvm.dbg.declare` 发射（SPEC-0527）。

use inkwell::values::{BasicValue, InstructionOpcode, InstructionValue};

use super::{FunctionLowerer, LlvmAdapterError};
use crate::{
    llvm::debug::{DebugEmitter, DebugVarDecl},
    ssa::model::{EntityId, EntityType},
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

impl FunctionLowerer<'_, '_, '_, '_, '_> {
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
                    if !DebugEmitter::is_scalar_debug_type(self.module, ssa_ty) && !is_ptr {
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
                            storage: alloca,
                            before: first_inst,
                        },
                    )?;
                    if let Some(def_inst) = llvm_val.as_instruction_value() {
                        if let Some(after) = first_non_phi_after(def_inst) {
                            self.builder.position_before(&after);
                            self.set_debug_location(&local.origin)?;
                            self.builder.build_store(alloca, llvm_val)?;
                        }
                    } else {
                        self.builder.position_before(&first_inst);
                        self.set_debug_location(&local.origin)?;
                        self.builder.build_store(alloca, llvm_val)?;
                    }
                }
                (EntityId::Loan(loan_id), EntityType::Loan { target, .. }) => {
                    if !DebugEmitter::is_scalar_debug_type(self.module, target) {
                        continue;
                    }
                    let Some(&ptr) = self.loans.get(&loan_id) else {
                        continue;
                    };
                    let anchor = match ptr.as_instruction_value() {
                        Some(def_inst) => first_non_phi_after(def_inst),
                        None => Some(first_inst),
                    };
                    if let Some(before) = anchor {
                        debug.declare_variable_before(
                            self.context,
                            self.module,
                            DebugVarDecl {
                                function: self.function.id,
                                local,
                                ssa_ty: target,
                                is_pointer_value: false,
                                storage: ptr,
                                before,
                            },
                        )?;
                    }
                }
                _ => {}
            }
        }
        self.builder.unset_current_debug_location();
        Ok(())
    }
}
