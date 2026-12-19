//! SPEC-0927：`koven.net.local_addr`／`koven.net.peer_addr` 的生成函数，以及接收路径共用的地址编码
//! （`netLocalAddr` 的 23 字节布局，SPEC-1033 含 scope）。从 `runtime/net.rs` 拆出，合同见该模块文档。

use super::*;

impl<'ctx> Natives<'ctx> {
    /// `i32 koven.net.local_addr(i64 fd, ptr raw, i64 length)`：一次 getsockname，把完整本端地址
    /// 写入调用方独占的字节数组前缀并返回 0；失败返回负状态码。
    /// `name` 为 helper 名，`syscall` 为 getsockname 或 getpeername（NET1 的 `peer_addr`）。
    pub(super) fn define_address_query(
        &self,
        llvm: &LlvmModule<'ctx>,
        name: &str,
        syscall: FunctionValue<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let function = self.function(
            llvm,
            name,
            int.fn_type(&[long.into(), pointer.into(), long.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let raw = function.get_nth_param(1).expect("raw").into_pointer_value();
        let length = function.get_nth_param(2).expect("length").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let query = block("query");
        let short = block("short");
        let failed = block("failed");
        let named = block("named");
        let unsupported = block("unsupported");

        // 数组不足 LOCAL_ADDR_SIZE 时不做系统调用、不写数组。
        b.position_at_end(entry);
        let too_short = b.build_int_compare(
            IntPredicate::SLT,
            length,
            long.const_int(LOCAL_ADDR_SIZE, false),
            "too_short",
        )?;
        b.build_conditional_branch(too_short, short, query)?;
        b.position_at_end(short);
        b.build_return(Some(&self.constant(INVALID_INPUT)))?;

        b.position_at_end(query);
        let storage = entry_alloca(b, self.storage, "sockaddr")?;
        b.build_store(storage, self.storage.const_zero())?;
        let size = entry_alloca(b, int, "sockaddr_length")?;
        b.build_store(size, int.const_int(STORAGE_SIZE as u64, false))?;
        let fd = b.build_int_truncate(descriptor, int, "fd")?;
        let result = self.call(
            b,
            syscall,
            &[fd.into(), storage.into(), size.into()],
            "named",
        )?;
        let error = b.build_int_compare(IntPredicate::SLT, result, self.constant(0), "error")?;
        b.build_conditional_branch(error, failed, named)?;

        b.position_at_end(failed);
        let status = self.status_from_errno(b)?;
        b.build_return(Some(&status))?;

        b.position_at_end(unsupported);
        b.build_return(Some(&self.constant(UNSUPPORTED)))?;

        b.position_at_end(named);
        self.emit_raw_address(b, function, storage, raw, self.constant(0), unsupported)?;
        Ok(function)
    }

    /// 从当前块起把 `storage` 中宿主给出的地址按 `netLocalAddr` 编码写入 `raw[0..23)` 并返回 `ok`：
    /// `raw[0]` 为 4 或 6，`raw[1..3]` 为网络序端口，`raw[3..19)` 为网络序地址（IPv4 只写前 4 字节），
    /// `raw[19..23)` 为网络序 scope id（IPv4 写 0）。地址族不是 IPv4/IPv6 时跳到 `unsupported`，不写数组。
    /// SPEC-1033：IPv6 的非零 scope id 如实写出，不再报 Unsupported；不检查是否为链路本地地址。
    /// 调用方已确认 `raw` 至少 23 字节。
    pub(super) fn emit_raw_address(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        storage: PointerValue<'ctx>,
        raw: PointerValue<'ctx>,
        ok: IntValue<'ctx>,
        unsupported: inkwell::basic_block::BasicBlock<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let block = |name| self.context.append_basic_block(function, name);
        let v4 = block("ipv4");
        let not_v4 = block("not_v4");
        let v6 = block("ipv6");
        let family = self.load_family(b, storage)?;
        let is_v4 = b.build_int_compare(
            IntPredicate::EQ,
            family,
            self.constant(libc::AF_INET),
            "is_v4",
        )?;
        b.build_conditional_branch(is_v4, v4, not_v4)?;
        b.position_at_end(not_v4);
        let is_v6 = b.build_int_compare(
            IntPredicate::EQ,
            family,
            self.constant(libc::AF_INET6),
            "is_v6",
        )?;
        b.build_conditional_branch(is_v6, v6, unsupported)?;

        // raw[0] 为 4 或 6，raw[1..3] 为网络序端口，raw[3..] 为网络序地址，raw[19..23) 为网络序 scope；
        // sockaddr 的端口在偏移 2，IPv4 地址在偏移 4，IPv6 地址在偏移 8。
        let fill = |b: &Builder<'ctx>, version: u64, from: u64, bytes: u64, scope| {
            b.build_store(raw, self.byte.const_int(version, false))?;
            let port = self.byte_slot(b, raw, 1)?;
            b.build_memcpy(
                port,
                1,
                self.byte_slot(b, storage, 2)?,
                1,
                long.const_int(2, false),
            )?;
            let address = self.byte_slot(b, raw, 3)?;
            b.build_memcpy(
                address,
                1,
                self.byte_slot(b, storage, from)?,
                1,
                long.const_int(bytes, false),
            )?;
            self.store_big_endian(b, raw, ENDPOINT_SIZE, scope, 4)?;
            b.build_return(Some(&ok))?;
            Ok::<_, LlvmAdapterError>(())
        };

        b.position_at_end(v4);
        fill(b, 4, 4, 4, self.constant(0))?;

        // sockaddr_in6 的 scope id 在偏移 24，按宿主字节序存放。
        b.position_at_end(v6);
        let scope = b.build_load(int, self.byte_slot(b, storage, SCOPE_OFFSET)?, "scope")?;
        inkwell::values::BasicValue::as_instruction_value(&scope)
            .expect("load")
            .set_alignment(1)
            .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
        fill(b, 6, 8, 16, scope.into_int_value())
    }
}
