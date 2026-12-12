//! SPEC-0919：channel 操作的指令降级（共享状态与辅助函数由 runtime 实现）。
use super::super::*;
use crate::ssa::model::{ChannelEnd, SsaTypeKind};

impl<'ctx, 'llvm, 'ssa, 'functions, 'sources>
    FunctionLowerer<'ctx, 'llvm, 'ssa, 'functions, 'sources>
{
    pub(super) fn lower_instruction_channel(
        &mut self,
        instruction: &Instruction,
        results: Vec<ValueId>,
    ) -> Result<(), LlvmAdapterError> {
        let [result] = results.as_slice() else {
            return Err(invalid_result_count("channel", 1, results.len()));
        };
        let runtime = self.dependencies.runtime;
        let types = self.dependencies.type_map;
        let name = value_name(*result);
        let value = match &instruction.operation {
            Operation::ChannelOpen { channel } => runtime.emit_channel_open(
                &self.builder,
                self.llvm_function,
                types,
                *channel,
                &name,
            )?,
            Operation::ChannelSend { sender, value } => {
                let element = self.channel_element(*sender, ChannelEnd::Sender)?;
                let state = self.shared_owner_pointer(*sender)?;
                runtime.emit_channel_send(
                    self.module,
                    &self.builder,
                    self.llvm_function,
                    types,
                    element,
                    state,
                    self.value(*value)?,
                    &name,
                )?
            }
            Operation::SenderClone { sender } => {
                let state = self.shared_owner_pointer(*sender)?;
                runtime.emit_sender_clone(&self.builder, state)?
            }
            Operation::ChannelReceive { receiver } => {
                let element = self.channel_element(*receiver, ChannelEnd::Receiver)?;
                let state = self.shared_owner_pointer(*receiver)?;
                let nullable = value_type(self.function, *result)?;
                let null = types.basic_type(nullable)?.const_zero();
                runtime.emit_channel_receive(
                    &self.builder,
                    self.llvm_function,
                    types,
                    element,
                    state,
                    |value| {
                        if element == nullable {
                            Ok(value)
                        } else {
                            self.wrap_present(nullable, value)
                        }
                    },
                    null,
                    &name,
                )?
            }
            _ => {
                return Err(LlvmAdapterError::InvalidSsa(
                    "非 channel 操作进入 channel 降级".to_owned(),
                ));
            }
        };
        self.values.insert(*result, value);
        Ok(())
    }

    /// 端点（值或借用）的元素类型。
    fn channel_element(
        &self,
        endpoint: EntityId,
        end: ChannelEnd,
    ) -> Result<SsaTypeId, LlvmAdapterError> {
        match self.module.type_kind(self.shared_owner_type(endpoint)?) {
            Some(SsaTypeKind::ChannelEndpoint {
                element,
                end: actual,
            }) if *actual == end => Ok(*element),
            _ => Err(LlvmAdapterError::InvalidSsa(
                "channel 操作的端点类型不匹配".to_owned(),
            )),
        }
    }

    /// 收到的值包装为 `T?`（ADR-0033：niche 内联直接使用值；`{present, payload}` 置 present；
    /// 句柄型可空直接使用指针）。
    fn wrap_present(
        &self,
        nullable: SsaTypeId,
        value: BasicValueEnum<'ctx>,
    ) -> Result<BasicValueEnum<'ctx>, LlvmAdapterError> {
        let tagged = match self.module.inline_nullable(nullable) {
            Some((_, niche)) => !niche,
            None => self.module.presence_payload_type(nullable).is_some(),
        };
        if !tagged {
            return Ok(value);
        }
        let header = self
            .dependencies
            .type_map
            .basic_type(nullable)?
            .into_struct_type()
            .const_zero();
        let present = self.context.bool_type().const_int(1, false);
        let header = self
            .builder
            .build_insert_value(header, present, 0, "received.present")?;
        Ok(self
            .builder
            .build_insert_value(header, value, 1, "received")?
            .into_struct_value()
            .into())
    }
}
