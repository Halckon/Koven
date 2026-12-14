//! SPEC-0927：`koven.net` 原语到宿主 helper 的调用（见 `runtime/net.rs`）。
use super::super::*;
use crate::ssa::model::NetCall;

impl<'ctx, 'llvm, 'ssa, 'functions, 'sources>
    FunctionLowerer<'ctx, 'llvm, 'ssa, 'functions, 'sources>
{
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(super) fn lower_instruction_net(
        &mut self,
        call: NetCall<LoanId, ValueId>,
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
            NetCall::TcpConnect {
                high,
                low,
                family_port,
            } => {
                let nets = self.dependencies.runtime.nets()?;
                self.call_integer(
                    nets.tcp_connect,
                    &[
                        self.int_value(high)?.into(),
                        self.int_value(low)?.into(),
                        self.int_value(family_port)?.into(),
                    ],
                    &name,
                )?
            }
            // 经监听 token 的 loan 读出描述符；helper 不保留它，新描述符由调用方立即 adopt。
            NetCall::Accept { handle } => {
                let nets = self.dependencies.runtime.nets()?;
                let descriptor = self
                    .builder
                    .build_load(
                        self.context.i64_type(),
                        self.access(PlaceAccess::Loan(handle))?,
                        &format!("{name}.fd"),
                    )?
                    .into_int_value();
                self.call_integer(nets.accept, &[descriptor.into()], &name)?
            }
            // 描述符原样成为 i64 token；之后由 token 唯一负责关闭。
            NetCall::Adopt { descriptor } => self.int_value(descriptor)?,
            NetCall::Close { handle } => {
                let nets = self.dependencies.runtime.nets()?;
                self.call_integer(nets.close, &[self.int_value(handle)?.into()], &name)?
            }
            // 经 token loan 读出描述符，地址数组按原存储的数据指针与长度交给 helper；
            // helper 不保留指针。
            NetCall::LocalAddr { handle, raw } => {
                let nets = self.dependencies.runtime.nets()?;
                let descriptor = self
                    .builder
                    .build_load(
                        self.context.i64_type(),
                        self.access(PlaceAccess::Loan(handle))?,
                        &format!("{name}.fd"),
                    )?
                    .into_int_value();
                let (data, length) = self.byte_array_parts(raw, &name)?;
                let length = self.builder.build_int_s_extend_or_bit_cast(
                    length,
                    self.context.i64_type(),
                    &format!("{name}.length"),
                )?;
                self.call_integer(
                    nets.local_addr,
                    &[descriptor.into(), data.into(), length.into()],
                    &name,
                )?
            }
        };
        self.values.insert(*result, value.into());
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    pub(super) fn lower_instruction_net(
        &mut self,
        _: NetCall<LoanId, ValueId>,
        _: &[ValueId],
    ) -> Result<(), LlvmAdapterError> {
        Err(LlvmAdapterError::Unsupported(
            "networking requires a supported native host".into(),
        ))
    }
}
