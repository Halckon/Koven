//! NET1 第 1 步：`TcpStream` 的建立 helper（Guide v0.87 网络 owner，SPEC-0971）。
//!
//! - `i64 koven.net.tcp_connect(i64 high, i64 low, i64 family_port)`：地址编码同 `tcp_open`；
//!   socket（Linux 原子 `SOCK_CLOEXEC`）、macOS 补 `FD_CLOEXEC` 与 `SO_NOSIGPIPE`、一次 connect。
//!   成功返回描述符。任一步失败都先取 errno 再关闭尚未发布的描述符，返回负状态码；
//!   connect 遇 EINTR 同样关闭并返回 Other，不重连。
//! - `i64 koven.net.accept(i64 fd)`：只在 EINTR 时重试；Linux 用 `accept4(SOCK_CLOEXEC)`，
//!   macOS 用 accept 后补 `FD_CLOEXEC`，配置失败先取 errno 再关闭新描述符。`SO_NOSIGPIPE` 从监听器
//!   继承，不在 accept 之后设置：对端此时可能已重置连接，macOS 对这种描述符的 setsockopt 报 EINVAL，
//!   连接会被误当作 accept 失败丢弃；重置应由随后的读写报告（SPEC-1335）。
//!   不取对端地址（step 2 的 `peerAddr` 另行读取）。
//!
//! - SPEC-1034：`i64 koven.net.tcp_connect_timed(i64 high, i64 low, i64 family_port, i64 deadline)`：
//!   端点字与 `tcp_connect` 相同（`scope << 32 | family << 16 | port`，SPEC-1033 合流后带 scope），同一个
//!   `encode_endpoint` 写 `sin6_scope_id`。
//!   截止时间已过时不创建 socket、直接返回 -11。否则以非阻塞方式创建（Linux `SOCK_NONBLOCK`，macOS
//!   `fcntl`），connect 报 EINPROGRESS（或 EINTR，连接在后台继续）后等 POLLOUT，再读 `SO_ERROR`：0 为
//!   成功，清除 `O_NONBLOCK` 后发布；非 0 按公共表分类（宿主 ETIMEDOUT 仍为 Other）；到期关闭描述符并
//!   返回 -11。任何失败都只关闭一次未发布的描述符。
//! - `koven.net.accept` 与 SPEC-1034 的 `i64 koven.net.accept_timed(i64 fd, i64 deadline)` 共用一个
//!   生成函数：监听器已非阻塞，先在等待循环里等 POLLIN（无时限形态 `poll(-1)`），再 accept；EINTR 与
//!   EAGAIN（连接在其间被重置）回到等待。到期返回 -11，不取走连接。macOS 上 accept 得到的描述符继承
//!   监听器的 `O_NONBLOCK`，发布前清除（Linux 的 accept4 不继承）。
//!
//! 两个 helper 都不改进程信号状态：Linux 的 SIGPIPE 屏蔽在 step 2 的 send 上用 `MSG_NOSIGNAL`，
//! macOS 在 connect 的描述符与监听器上设 `SO_NOSIGPIPE`，accept 得到的流继承后者。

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

    /// macOS 给新流描述符设 `FD_CLOEXEC`，失败跳到 `failed`；Linux 已由 socket/accept4 原子设定，
    /// 此处不生成代码。返回时 builder 位于成功路径。
    #[cfg_attr(target_os = "linux", allow(unused_variables))]
    fn set_stream_cloexec(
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
        }
        Ok(())
    }

    /// macOS 设 `SO_NOSIGPIPE`，失败跳到 `failed`；Linux 在每次 send 上用 `MSG_NOSIGNAL`，此处不生成
    /// 代码。只用于尚未连接的描述符（connect 之前的流、监听器）。返回时 builder 位于成功路径。
    #[cfg_attr(target_os = "linux", allow(unused_variables))]
    pub(super) fn set_nosigpipe(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        descriptor: IntValue<'ctx>,
        failed: BasicBlock<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        #[cfg(target_os = "macos")]
        {
            let block = |name| self.context.append_basic_block(function, name);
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

    /// `i64 koven.net.tcp_connect(i64 high, i64 low, i64 family_port)`，或 SPEC-1034 的
    /// `i64 koven.net.tcp_connect_timed(..., i64 deadline)`；端点字同 `tcp_open`（含 SPEC-1033 scope），
    /// 两种形态都经由同一个 `encode_endpoint`。
    pub(super) fn define_tcp_connect(
        &self,
        llvm: &LlvmModule<'ctx>,
        timed: bool,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let long = self.long;
        let mut parameters: Vec<inkwell::types::BasicMetadataTypeEnum<'ctx>> =
            vec![long.into(), long.into(), long.into()];
        if timed {
            parameters.push(long.into());
        }
        let function = self.function(
            llvm,
            if timed {
                "koven.net.tcp_connect_timed"
            } else {
                "koven.net.tcp_connect"
            },
            long.fn_type(&parameters, false),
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

        // SPEC-1034：截止时间已过时不创建 socket；时钟失败按 errno 返回（尚无描述符）。
        let deadline = if timed {
            let deadline = function
                .get_nth_param(3)
                .expect("deadline")
                .into_int_value();
            let now = self.monotonic_now(b, function, socket_failed)?;
            let expired = b.build_int_compare(IntPredicate::SGE, now, deadline, "expired")?;
            let early = block("expired_before_socket");
            let open = block("open");
            b.build_conditional_branch(expired, early, open)?;
            b.position_at_end(early);
            self.return_status(b, self.constant(TIMED_OUT))?;
            b.position_at_end(open);
            Some(deadline)
        } else {
            None
        };

        #[cfg(target_os = "linux")]
        let socket_type =
            libc::SOCK_STREAM | libc::SOCK_CLOEXEC | if timed { libc::SOCK_NONBLOCK } else { 0 };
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

        // 失败路径（含无时限 connect 的 EINTR）：先取 errno，再关闭未发布的描述符，不重连。
        b.position_at_end(failed);
        let status = self.status_from_errno(b)?;
        self.call(b, self.close, &[descriptor.into()], "close_failed")?;
        b.build_return(Some(&b.build_int_s_extend(status, long, "status")?))?;

        b.position_at_end(created);
        self.set_stream_cloexec(b, function, descriptor, failed)?;
        self.set_nosigpipe(b, function, descriptor, failed)?;
        #[cfg(target_os = "macos")]
        if timed {
            self.set_nonblocking(b, function, descriptor, true, failed)?;
        }
        let result = self.call(
            b,
            self.connect,
            &[descriptor.into(), storage.into(), length.into()],
            "connected",
        )?;
        let error =
            b.build_int_compare(IntPredicate::SLT, result, self.constant(0), "connect_error")?;
        match deadline {
            None => b.build_conditional_branch(error, failed, connected)?,
            Some(deadline) => {
                let pending = block("connect_pending");
                let timed_out = block("connect_timed_out");
                let refused = block("connect_refused");
                let established = block("established");
                b.build_conditional_branch(error, pending, established)?;

                // EINPROGRESS 是非阻塞 connect 的常态；EINTR 时连接同样在后台继续（POSIX connect）。
                b.position_at_end(pending);
                let errno = self.errno_value(b)?;
                let in_progress = b.build_int_compare(
                    IntPredicate::EQ,
                    errno,
                    self.constant(libc::EINPROGRESS),
                    "in_progress",
                )?;
                let interrupted = b.build_int_compare(
                    IntPredicate::EQ,
                    errno,
                    self.constant(libc::EINTR),
                    "interrupted",
                )?;
                let waiting = b.build_or(in_progress, interrupted, "waiting")?;
                let wait_entry = block("connect_wait");
                b.build_conditional_branch(waiting, wait_entry, failed)?;
                b.position_at_end(wait_entry);
                let head = self.emit_wait(
                    b,
                    function,
                    descriptor,
                    libc::POLLOUT,
                    Some(deadline),
                    (timed_out, failed),
                )?;
                let pending_error = self.pending_socket_error(b, function, descriptor, failed)?;
                let clean = b.build_int_compare(
                    IntPredicate::EQ,
                    pending_error,
                    self.constant(0),
                    "so_error_clean",
                )?;
                b.build_conditional_branch(clean, established, refused)?;
                // emit_wait 不给调用方所在块加终结指令；从这里进入循环头。
                b.position_at_end(wait_entry);
                b.build_unconditional_branch(head)?;

                // SO_ERROR 非 0：按公共表分类（宿主 ETIMEDOUT 不在表中，仍为 Other）。
                b.position_at_end(refused);
                let status = self.status_from_code_with(b, pending_error, &[])?;
                self.call(b, self.close, &[descriptor.into()], "close_refused")?;
                self.return_status(b, status)?;

                b.position_at_end(timed_out);
                self.call(b, self.close, &[descriptor.into()], "close_timed_out")?;
                self.return_status(b, self.constant(TIMED_OUT))?;

                // 发布前恢复阻塞模式：无时限的读写仍是普通阻塞调用。
                b.position_at_end(established);
                self.set_nonblocking(b, function, descriptor, false, failed)?;
                b.build_unconditional_branch(connected)?
            }
        };

        b.position_at_end(connected);
        b.build_return(Some(&b.build_int_s_extend(descriptor, long, "fd")?))?;
        Ok(function)
    }

    /// `i64 koven.net.accept(i64 fd)` 或 SPEC-1034 的 `i64 koven.net.accept_timed(i64 fd, i64 deadline)`：
    /// 返回新的已连接描述符或负状态码。
    pub(super) fn define_accept(
        &self,
        llvm: &LlvmModule<'ctx>,
        timed: bool,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let function = if timed {
            self.function(
                llvm,
                "koven.net.accept_timed",
                long.fn_type(&[long.into(), long.into()], false),
            )
        } else {
            self.function(
                llvm,
                "koven.net.accept",
                long.fn_type(&[long.into()], false),
            )
        };
        let listener = function.get_nth_param(0).expect("fd").into_int_value();
        let deadline = timed.then(|| {
            function
                .get_nth_param(1)
                .expect("deadline")
                .into_int_value()
        });
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let timed_out = block("accept_timed_out");
        let wait_failed = block("wait_failed");
        let refused = block("accept_failed");
        let accepted = block("accepted");
        let failed = block("failed_close");
        let ready = block("ready");

        b.position_at_end(entry);
        let fd = b.build_int_truncate(listener, int, "listener")?;
        let head = self.emit_wait(
            b,
            function,
            fd,
            libc::POLLIN,
            deadline,
            (timed_out, wait_failed),
        )?;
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
        b.position_at_end(entry);
        b.build_unconditional_branch(head)?;

        // EINTR 与 EAGAIN（就绪后连接被对端重置、已被取走）回到等待；其他 errno 原样分类返回。
        b.position_at_end(refused);
        self.retry_on_would_block(b, function, head, &[])?;

        b.position_at_end(timed_out);
        self.return_status(b, self.constant(TIMED_OUT))?;

        b.position_at_end(wait_failed);
        let status = self.status_from_errno(b)?;
        self.return_status(b, status)?;

        b.position_at_end(failed);
        let status = self.status_from_errno(b)?;
        self.call(b, self.close, &[descriptor.into()], "close_failed")?;
        b.build_return(Some(&b.build_int_s_extend(status, long, "status")?))?;

        b.position_at_end(accepted);
        self.set_stream_cloexec(b, function, descriptor, failed)?;
        // macOS 的 accept 让新描述符继承监听器的 O_NONBLOCK；流必须是阻塞的。
        #[cfg(target_os = "macos")]
        self.set_nonblocking(b, function, descriptor, false, failed)?;
        b.build_unconditional_branch(ready)?;

        b.position_at_end(ready);
        b.build_return(Some(&b.build_int_s_extend(descriptor, long, "fd")?))?;
        Ok(function)
    }
}
