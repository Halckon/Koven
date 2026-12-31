//! ADR-0036 根槽：入口栈槽、当前值读取与 thunk 环境投影。
use super::*;
use crate::ssa::capture_slot::CaptureSlot;

impl FunctionLowerer<'_, '_, '_, '_, '_> {
    pub(super) fn lower_capture_slot(
        &mut self,
        instruction: &Instruction,
        slot: CaptureSlot,
    ) -> Result<(), LlvmAdapterError> {
        match slot {
            CaptureSlot::Open { value } => {
                let result = capture_slot_loan(instruction)?;
                let pointer = self.entry_alloca(
                    self.local_storage_type(value_type(self.function, value)?)?,
                    &format!("l{}", result.index()),
                )?;
                self.builder.build_store(pointer, self.value(value)?)?;
                self.loans.insert(result, pointer);
            }
            CaptureSlot::Close { slot } => {
                let results = value_results(instruction)?;
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("capture slot close", 1, results.len()));
                };
                let value = self.builder.build_load(
                    self.dependencies
                        .type_map
                        .basic_type(value_type(self.function, *result)?)?,
                    self.access(PlaceAccess::Loan(slot))?,
                    &value_name(*result),
                )?;
                self.values.insert(*result, value);
            }
            CaptureSlot::Project { environment, field } => {
                let result = capture_slot_loan(instruction)?;
                let layout = self
                    .function
                    .entity(EntityId::Loan(environment))
                    .map(|entity| entity.ty.semantic_type())
                    .ok_or_else(|| {
                        LlvmAdapterError::InvalidSsa("capture environment is missing".to_owned())
                    })?;
                let stored = self.builder.build_struct_gep(
                    self.dependencies.type_map.aggregate_type(layout)?,
                    self.access(PlaceAccess::Loan(environment))?,
                    field as u32,
                    "capture.slot",
                )?;
                let pointer = self
                    .builder
                    .build_load(
                        self.context.ptr_type(inkwell::AddressSpace::default()),
                        stored,
                        &format!("l{}", result.index()),
                    )?
                    .into_pointer_value();
                self.loans.insert(result, pointer);
            }
        }
        Ok(())
    }
}

fn capture_slot_loan(
    instruction: &Instruction,
) -> Result<crate::ssa::model::LoanId, LlvmAdapterError> {
    match instruction.results.as_slice() {
        [EntityId::Loan(loan)] => Ok(*loan),
        results => Err(invalid_result_count("capture slot", 1, results.len())),
    }
}
