//! NET1 第 1 步：`TcpStream` 的建立 helper（Guide v0.87 网络 owner，SPEC-0971）。
//!
//! - `i64 koven.net.tcp_connect(i64 high, i64 low, i32 family_port)`：地址编码同 `tcp_open`；
//!   socket（Linux 原子 `SOCK_CLOEXEC`）、macOS 补 `FD_CLOEXEC` 与 `SO_NOSIGPIPE`、一次 connect。
//!   成功返回描述符。任一步失败都先取 errno 再关闭尚未发布的描述符，返回负状态码；
//!   connect 遇 EINTR 同样关闭并返回 Other，不重连。
//! - `i64 koven.net.accept(i64 fd)`：只在 EINTR 时重试；Linux 用 `accept4(SOCK_CLOEXEC)`，
//!   macOS 用 accept 后补 `FD_CLOEXEC` 与 `SO_NOSIGPIPE`，配置失败先取 errno 再关闭新描述符。
//!   不取对端地址（step 2 的 `peerAddr` 另行读取）。
//!
//! 两个 helper 都不改进程信号状态：Linux 的 SIGPIPE 屏蔽在 step 2 的 send 上用 `MSG_NOSIGNAL`，
//! macOS 在每个流描述符上设 `SO_NOSIGPIPE`。

use inkwell::basic_block::BasicBlock;

use super::*;

impl<'ctx> Natives<'ctx> {
    /// 读取原始 errno。
    pub(super) fn errno_value(
        &self,
        b: &Builder<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let address = match b
            .build_call(self.errno, &[], "errno_address")?
            .try_as_basic_value()
        {
            ValueKind::Basic(value) => value.into_pointer_value(),
            _ => {
                return Err(LlvmAdapterError::Build(
                    "errno accessor returned no value".into(),
                ));
            }
        };
        Ok(b.build_load(self.int, address, "errno")?.into_int_value())
    }

    /// 发布前配置新流描述符：macOS 设 `FD_CLOEXEC` 与 `SO_NOSIGPIPE`，任一失败跳到 `failed`；
    /// Linux 已由 socket/accept4 原子设定 CLOEXEC，此处不生成代码。返回时 builder 位于成功路径。
    #[cfg_attr(target_os = "linux", allow(unused_variables))]
    fn configure_stream(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        descriptor: IntValue<'ctx>,
        failed: BasicBlock<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        #[cfg(target_os = "macos")]
        {
            let block = |name| self.context.append_basic_block(function, name);
            let set = self.call(
                b,
                self.fcntl,
                &[
                    descriptor.into(),
                    self.constant(libc::F_SETFD).into(),
                    self.constant(libc::FD_CLOEXEC).into(),
                ],
                "cloexec",
            )?;
            let cloexec_ok = block("cloexec_ok");
            let error =
                b.build_int_compare(IntPredicate::SLT, set, self.constant(0), "fcntl_error")?;
            b.build_conditional_branch(error, failed, cloexec_ok)?;
            b.position_at_end(cloexec_ok);
            let flag = entry_alloca(b, self.int, "nosigpipe_flag")?;
            b.build_store(flag, self.constant(1))?;
            let quiet = self.set_option(
                b,
                descriptor,
                libc::SOL_SOCKET,
                libc::SO_NOSIGPIPE,
                flag,
                "nosigpipe",
            )?;
            let quiet_ok = block("nosigpipe_ok");
            let error = b.build_int_compare(
                IntPredicate::SLT,
                quiet,
                self.constant(0),
                "nosigpipe_error",
            )?;
            b.build_conditional_branch(error, failed, quiet_ok)?;
            b.position_at_end(quiet_ok);
        }
        Ok(())
    }

    /// `i64 koven.net.tcp_connect(i64 high, i64 low, i32 family_port)`。
    pub(super) fn define_tcp_connect(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let function = self.function(
            llvm,
            "koven.net.tcp_connect",
            long.fn_type(&[long.into(), long.into(), int.into()], false),
        );
        let high = function.get_nth_param(0).expect("high").into_int_value();
        let low = function.get_nth_param(1).expect("low").into_int_value();
        let family_port = function
            .get_nth_param(2)
            .expect("family_port")
            .into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let Endpoint {
            storage,
            domain,
            length,
            ..
        } = self.encode_endpoint(b, function, high, low, family_port)?;
        let socket_failed = block("socket_failed");
        let created = block("created");
        let failed = block("failed_close");
        let connected = block("connected");

        #[cfg(target_os = "linux")]
        let socket_type = libc::SOCK_STREAM | libc::SOCK_CLOEXEC;
        #[cfg(target_os = "macos")]
        let socket_type = libc::SOCK_STREAM;
        let descriptor = self.call(
            b,
            self.socket,
            &[
                domain.into(),
                self.constant(socket_type).into(),
                self.constant(0).into(),
            ],
            "descriptor",
        )?;
        let negative = b.build_int_compare(
            IntPredicate::SLT,
            descriptor,
            self.constant(0),
            "socket_error",
        )?;
        b.build_conditional_branch(negative, socket_failed, created)?;

        b.position_at_end(socket_failed);
        let status = self.status_from_errno(b)?;
        b.build_return(Some(&b.build_int_s_extend(status, long, "status")?))?;

        // 失败路径（含 connect 的 EINTR）：先取 errno，再关闭未发布的描述符，不重连。
        b.position_at_end(failed);
        let status = self.status_from_errno(b)?;
        self.call(b, self.close, &[descriptor.into()], "close_failed")?;
        b.build_return(Some(&b.build_int_s_extend(status, long, "status")?))?;

        b.position_at_end(created);
        self.configure_stream(b, function, descriptor, failed)?;
        let result = self.call(
            b,
            self.connect,
            &[descriptor.into(), storage.into(), length.into()],
            "connected",
        )?;
        let error =
            b.build_int_compare(IntPredicate::SLT, result, self.constant(0), "connect_error")?;
        b.build_conditional_branch(error, failed, connected)?;

        b.position_at_end(connected);
        b.build_return(Some(&b.build_int_s_extend(descriptor, long, "fd")?))?;
        Ok(function)
    }

    /// `i64 koven.net.accept(i64 fd)`：返回新的已连接描述符或负状态码。
    pub(super) fn define_accept(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let function = self.function(
            llvm,
            "koven.net.accept",
            long.fn_type(&[long.into()], false),
        );
        let listener = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let attempt = block("attempt");
        let refused = block("accept_failed");
        let give_up = block("give_up");
        let accepted = block("accepted");
        let failed = block("failed_close");
        let ready = block("ready");

        b.position_at_end(entry);
        let fd = b.build_int_truncate(listener, int, "listener")?;
        b.build_unconditional_branch(attempt)?;

        b.position_at_end(attempt);
        let null = pointer.const_null();
        #[cfg(target_os = "linux")]
        let arguments: [BasicMetadataValueEnum<'ctx>; 4] = [
            fd.into(),
            null.into(),
            null.into(),
            self.constant(libc::SOCK_CLOEXEC).into(),
        ];
        #[cfg(target_os = "macos")]
        let arguments: [BasicMetadataValueEnum<'ctx>; 3] = [fd.into(), null.into(), null.into()];
        let descriptor = self.call(b, self.accept, &arguments, "descriptor")?;
        let error = b.build_int_compare(
            IntPredicate::SLT,
            descriptor,
            self.constant(0),
            "accept_error",
        )?;
        b.build_conditional_branch(error, refused, accepted)?;

        // 只有 EINTR 重试；其他 errno 原样分类返回。
        b.position_at_end(refused);
        let errno = self.errno_value(b)?;
        let interrupted = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::EINTR),
            "interrupted",
        )?;
        b.build_conditional_branch(interrupted, attempt, give_up)?;
        b.position_at_end(give_up);
        let status = self.status_from_errno(b)?;
        b.build_return(Some(&b.build_int_s_extend(status, long, "status")?))?;

        b.position_at_end(failed);
        let status = self.status_from_errno(b)?;
        self.call(b, self.close, &[descriptor.into()], "close_failed")?;
        b.build_return(Some(&b.build_int_s_extend(status, long, "status")?))?;

        b.position_at_end(accepted);
        self.configure_stream(b, function, descriptor, failed)?;
        b.build_unconditional_branch(ready)?;

        b.position_at_end(ready);
        b.build_return(Some(&b.build_int_s_extend(descriptor, long, "fd")?))?;
        Ok(function)
    }
}
