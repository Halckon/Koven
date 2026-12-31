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
                let helper = self.dependencies.runtime.nets()?.accept;
                let descriptor = self.loaned_descriptor(handle, &name)?;
                self.call_integer(helper, &[descriptor.into()], &name)?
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
                let helper = self.dependencies.runtime.nets()?.local_addr;
                self.call_with_bytes(helper, handle, raw, &[], &name)?
            }
            NetCall::PeerAddr { handle, raw } => {
                let helper = self.dependencies.runtime.nets()?.peer_addr;
                self.call_with_bytes(helper, handle, raw, &[], &name)?
            }
            // NET1：读写直接使用调用方数组的存储；helper 不保留指针，也不改变数组长度。
            NetCall::Read { handle, raw } => {
                let helper = self.dependencies.runtime.nets()?.read;
                self.call_with_bytes(helper, handle, raw, &[], &name)?
            }
            NetCall::Write {
                handle,
                bytes,
                offset,
            } => {
                let helper = self.dependencies.runtime.nets()?.write;
                let offset = self.int_value(offset)?;
                self.call_with_bytes(helper, handle, bytes, &[offset.into()], &name)?
            }
            NetCall::ShutdownWrite { handle } => {
                let helper = self.dependencies.runtime.nets()?.shutdown_write;
                let descriptor = self.loaned_descriptor(handle, &name)?;
                self.call_integer(helper, &[descriptor.into()], &name)?
            }
            // NET2：数据报 socket 的创建同 tcp_open 的标量编码。
            NetCall::UdpOpen {
                high,
                low,
                family_port,
            } => {
                let nets = self.dependencies.runtime.nets()?;
                self.call_integer(
                    nets.udp_open,
                    &[
                        self.int_value(high)?.into(),
                        self.int_value(low)?.into(),
                        self.int_value(family_port)?.into(),
                    ],
                    &name,
                )?
            }
            NetCall::SendTo {
                handle,
                bytes,
                high,
                low,
                family_port,
            } => {
                let helper = self.dependencies.runtime.nets()?.send_to;
                let extra = [
                    self.int_value(high)?.into(),
                    self.int_value(low)?.into(),
                    self.int_value(family_port)?.into(),
                ];
                self.call_with_bytes(helper, handle, bytes, &extra, &name)?
            }
            // 两个独占数组都按原存储的数据指针与 i64 长度交付；helper 不保留任何指针。
            NetCall::ReceiveFrom {
                handle,
                buffer,
                raw,
            } => {
                let helper = self.dependencies.runtime.nets()?.receive_from;
                let (address, address_length) = self.byte_array_parts(raw, &name)?;
                let address_length = self.builder.build_int_s_extend_or_bit_cast(
                    address_length,
                    self.context.i64_type(),
                    &format!("{name}.raw_length"),
                )?;
                let extra = [address.into(), address_length.into()];
                self.call_with_bytes(helper, handle, buffer, &extra, &name)?
            }
            // NET3：区间端点以 i32 交付，helper 先按数组真实长度复查区间（纵深防御）。
            NetCall::WriteRange {
                handle,
                bytes,
                start,
                end,
            } => {
                let helper = self.dependencies.runtime.nets()?.write_range;
                let extra = [self.int_value(start)?.into(), self.int_value(end)?.into()];
                self.call_with_bytes(helper, handle, bytes, &extra, &name)?
            }
            NetCall::ReadRange {
                handle,
                buffer,
                start,
                end,
            } => {
                let helper = self.dependencies.runtime.nets()?.read_range;
                let extra = [self.int_value(start)?.into(), self.int_value(end)?.into()];
                self.call_with_bytes(helper, handle, buffer, &extra, &name)?
            }
            NetCall::SendToRange {
                handle,
                bytes,
                start,
                end,
                high,
                low,
                family_port,
            } => {
                let helper = self.dependencies.runtime.nets()?.send_to_range;
                let extra = [
                    self.int_value(start)?.into(),
                    self.int_value(end)?.into(),
                    self.int_value(high)?.into(),
                    self.int_value(low)?.into(),
                    self.int_value(family_port)?.into(),
                ];
                self.call_with_bytes(helper, handle, bytes, &extra, &name)?
            }
            NetCall::UdpConnect {
                high,
                low,
                family_port,
            } => {
                let nets = self.dependencies.runtime.nets()?;
                self.call_integer(
                    nets.udp_connect,
                    &[
                        self.int_value(high)?.into(),
                        self.int_value(low)?.into(),
                        self.int_value(family_port)?.into(),
                    ],
                    &name,
                )?
            }
            // NET3：主机名按 String view 的字节指针与长度交付，地址数组同 `LocalAddr`；helper 不保留
            // 任何指针。
            NetCall::Resolve { host, raw } => {
                let helper = self.dependencies.runtime.nets()?.resolve;
                let view = self.string_view(EntityId::Loan(host))?;
                let (address, address_length) = self.byte_array_parts(raw, &name)?;
                let address_length = self.builder.build_int_s_extend_or_bit_cast(
                    address_length,
                    self.context.i64_type(),
                    &format!("{name}.raw_length"),
                )?;
                let host_length = self.builder.build_int_s_extend_or_bit_cast(
                    view.length(),
                    self.context.i64_type(),
                    &format!("{name}.host_length"),
                )?;
                self.call_integer(
                    helper,
                    &[
                        view.bytes().into(),
                        host_length.into(),
                        address.into(),
                        address_length.into(),
                    ],
                    &name,
                )?
            }
            // SPEC-1045：实参同 `Resolve`，末尾加 i64 截止时间。
            NetCall::ResolveTimed {
                host,
                raw,
                deadline,
            } => {
                let helper = self.dependencies.runtime.nets()?.resolve_timed;
                let view = self.string_view(EntityId::Loan(host))?;
                let (address, address_length) = self.byte_array_parts(raw, &name)?;
                let address_length = self.builder.build_int_s_extend_or_bit_cast(
                    address_length,
                    self.context.i64_type(),
                    &format!("{name}.raw_length"),
                )?;
                let host_length = self.builder.build_int_s_extend_or_bit_cast(
                    view.length(),
                    self.context.i64_type(),
                    &format!("{name}.host_length"),
                )?;
                self.call_integer(
                    helper,
                    &[
                        view.bytes().into(),
                        host_length.into(),
                        address.into(),
                        address_length.into(),
                        self.int_value(deadline)?.into(),
                    ],
                    &name,
                )?
            }
            NetCall::Send {
                handle,
                bytes,
                start,
                end,
            } => {
                let helper = self.dependencies.runtime.nets()?.send;
                let extra = [self.int_value(start)?.into(), self.int_value(end)?.into()];
                self.call_with_bytes(helper, handle, bytes, &extra, &name)?
            }
            // SPEC-1034：截止时间是 i64 纳秒，作为各 helper 的最后一个实参。
            NetCall::Deadline { timeout } => {
                let nets = self.dependencies.runtime.nets()?;
                self.call_integer(nets.deadline, &[self.int_value(timeout)?.into()], &name)?
            }
            NetCall::TcpConnectTimed {
                high,
                low,
                family_port,
                deadline,
            } => {
                let nets = self.dependencies.runtime.nets()?;
                self.call_integer(
                    nets.tcp_connect_timed,
                    &[
                        self.int_value(high)?.into(),
                        self.int_value(low)?.into(),
                        self.int_value(family_port)?.into(),
                        self.int_value(deadline)?.into(),
                    ],
                    &name,
                )?
            }
            NetCall::AcceptTimed { handle, deadline } => {
                let helper = self.dependencies.runtime.nets()?.accept_timed;
                let descriptor = self.loaned_descriptor(handle, &name)?;
                let deadline = self.int_value(deadline)?;
                self.call_integer(helper, &[descriptor.into(), deadline.into()], &name)?
            }
            NetCall::ReadTimed {
                handle,
                buffer: bytes,
                start,
                end,
                deadline,
            }
            | NetCall::WriteTimed {
                handle,
                bytes,
                start,
                end,
                deadline,
            } => {
                let nets = self.dependencies.runtime.nets()?;
                let helper = if matches!(call, NetCall::ReadTimed { .. }) {
                    nets.read_timed
                } else {
                    nets.write_timed
                };
                let extra = [
                    self.int_value(start)?.into(),
                    self.int_value(end)?.into(),
                    self.int_value(deadline)?.into(),
                ];
                self.call_with_bytes(helper, handle, bytes, &extra, &name)?
            }
            NetCall::ReceiveFromTimed {
                handle,
                buffer,
                raw,
                deadline,
            } => {
                let helper = self.dependencies.runtime.nets()?.receive_from_timed;
                let (address, address_length) = self.byte_array_parts(raw, &name)?;
                let address_length = self.builder.build_int_s_extend_or_bit_cast(
                    address_length,
                    self.context.i64_type(),
                    &format!("{name}.raw_length"),
                )?;
                let extra = [
                    address.into(),
                    address_length.into(),
                    self.int_value(deadline)?.into(),
                ];
                self.call_with_bytes(helper, handle, buffer, &extra, &name)?
            }
            // SPEC-1044：UDP 发送的带时限形态，实参同各自的无时限区间形态，末尾加截止时间。
            NetCall::SendToTimed {
                handle,
                bytes,
                start,
                end,
                high,
                low,
                family_port,
                deadline,
            } => {
                let helper = self.dependencies.runtime.nets()?.send_to_timed;
                let extra = [
                    self.int_value(start)?.into(),
                    self.int_value(end)?.into(),
                    self.int_value(high)?.into(),
                    self.int_value(low)?.into(),
                    self.int_value(family_port)?.into(),
                    self.int_value(deadline)?.into(),
                ];
                self.call_with_bytes(helper, handle, bytes, &extra, &name)?
            }
            NetCall::SendTimed {
                handle,
                bytes,
                start,
                end,
                deadline,
            } => {
                let helper = self.dependencies.runtime.nets()?.send_timed;
                let extra = [
                    self.int_value(start)?.into(),
                    self.int_value(end)?.into(),
                    self.int_value(deadline)?.into(),
                ];
                self.call_with_bytes(helper, handle, bytes, &extra, &name)?
            }
        };
        self.values.insert(*result, value.into());
        Ok(())
    }

    /// 经 token loan 读出描述符（i64）；不转移 token。
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(super) fn loaned_descriptor(
        &mut self,
        handle: LoanId,
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        Ok(self
            .builder
            .build_load(
                self.context.i64_type(),
                self.access(PlaceAccess::Loan(handle))?,
                &format!("{name}.fd"),
            )?
            .into_int_value())
    }

    /// `helper(fd, data, length, extra...)`：描述符经 token loan 读出，字节数组按原存储的数据指针与
    /// i64 长度交付。
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn call_with_bytes(
        &mut self,
        helper: FunctionValue<'ctx>,
        handle: LoanId,
        bytes: LoanId,
        extra: &[BasicMetadataValueEnum<'ctx>],
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let descriptor = self.loaned_descriptor(handle, name)?;
        let (data, length) = self.byte_array_parts(bytes, name)?;
        let length = self.builder.build_int_s_extend_or_bit_cast(
            length,
            self.context.i64_type(),
            &format!("{name}.length"),
        )?;
        let mut arguments: Vec<BasicMetadataValueEnum<'ctx>> =
            vec![descriptor.into(), data.into(), length.into()];
        arguments.extend_from_slice(extra);
        self.call_integer(helper, &arguments, name)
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
