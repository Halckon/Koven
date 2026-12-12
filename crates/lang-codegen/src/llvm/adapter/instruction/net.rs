//! SPEC-0927：`koven.net` 原语到宿主 helper 的调用（见 `runtime/net.rs`）。
use super::super::*;
use crate::ssa::model::NetCall;

impl<'ctx, 'llvm, 'ssa, 'functions, 'sources>
    FunctionLowerer<'ctx, 'llvm, 'ssa, 'functions, 'sources>
{
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(super) fn lower_instruction_net(
        &mut self,
        call: NetCall<ValueId>,
        results: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        let [result] = results else {
            return Err(invalid_result_count("net primitive", 1, results.len()));
        };
        let name = value_name(*result);
        let value = match call {
            NetCall::TcpOpen {
                high,
                low,
                family_port,
            } => {
                let nets = self.dependencies.runtime.nets()?;
                self.call_integer(
                    nets.tcp_open,
                    &[
                        self.int_value(high)?.into(),
                        self.int_value(low)?.into(),
                        self.int_value(family_port)?.into(),
                    ],
                    &name,
                )?
            }
            // 描述符原样成为 i64 token；之后由 token 唯一负责关闭。
            NetCall::Adopt { descriptor } => self.int_value(descriptor)?,
            NetCall::LocalAddr { descriptor, part } => {
                let nets = self.dependencies.runtime.nets()?;
                self.call_integer(
                    nets.local_addr,
                    &[
                        self.int_value(descriptor)?.into(),
                        self.int_value(part)?.into(),
                    ],
                    &name,
                )?
            }
            NetCall::Close { handle } => {
                let nets = self.dependencies.runtime.nets()?;
                self.call_integer(nets.close, &[self.int_value(handle)?.into()], &name)?
            }
        };
        self.values.insert(*result, value.into());
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    pub(super) fn lower_instruction_net(
        &mut self,
        _: NetCall<ValueId>,
        _: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        Err(LlvmAdapterError::Unsupported(
            "networking requires a supported native host".into(),
        ))
    }
}
