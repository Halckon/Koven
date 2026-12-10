//! SPEC-0918：线程句柄的创建与 join（POSIX 策略由 runtime 实现）。
use super::super::*;

impl<'ctx, 'llvm, 'ssa, 'functions, 'sources>
    FunctionLowerer<'ctx, 'llvm, 'ssa, 'functions, 'sources>
{
    pub(super) fn lower_instruction_thread(
        &mut self,
        instruction: &Instruction,
        results: Vec<ValueId>,
    ) -> Result<(), LlvmAdapterError> {
        match &instruction.operation {
            Operation::ThreadSpawn { closure } => {
                let [result] = results.as_slice() else {
                    return Err(invalid_result_count("thread spawn", 1, results.len()));
                };
                let handle_slot = self.entry_alloca(
                    self.dependencies.runtime.size_type().into(),
                    &format!("{}.handle.slot", value_name(*result)),
                )?;
                let thread = self.dependencies.runtime.emit_thread_spawn(
                    &self.builder,
                    self.llvm_function,
                    self.dependencies.type_map,
                    value_type(self.function, *closure)?,
                    value_type(self.function, *result)?,
                    self.value(*closure)?,
                    handle_slot,
                    &value_name(*result),
                )?;
                self.values.insert(*result, thread);
            }
            Operation::ThreadJoin { thread } => {
                let Some(crate::ssa::model::SsaTypeKind::Thread { result: payload }) = self
                    .module
                    .type_kind(value_type(self.function, *thread)?)
                    .cloned()
                else {
                    return Err(LlvmAdapterError::InvalidSsa(
                        "thread join operand is not a thread handle".to_owned(),
                    ));
                };
                let name = results.first().map_or_else(
                    || format!("join.i{}", instruction.id.index()),
                    |r| value_name(*r),
                );
                let value = self.dependencies.runtime.emit_thread_join(
                    self.module,
                    &self.builder,
                    self.llvm_function,
                    self.dependencies.type_map,
                    payload,
                    self.value(*thread)?,
                    &name,
                )?;
                match (results.as_slice(), value) {
                    ([], None) => {}
                    ([result], Some(value)) => {
                        self.values.insert(*result, value);
                    }
                    _ => {
                        return Err(invalid_result_count("thread join", 1, results.len()));
                    }
                }
            }
            _ => {
                return Err(LlvmAdapterError::InvalidSsa(
                    "thread family received a foreign operation".to_owned(),
                ));
            }
        }
        Ok(())
    }
}
