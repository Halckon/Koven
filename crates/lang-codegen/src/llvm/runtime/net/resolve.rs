//! SPEC-1032（NET3）：主机名解析 helper（同步阻塞，宿主 `getaddrinfo`；Guide v0.94）。
//!
//! `i64 koven.net.resolve(ptr host, i64 host_len, ptr raw, i64 raw_len)`：
//! - `raw_len < 19`、`host_len ≤ 0` 或 `host_len > 254` 时不调用宿主，返回 InvalidInput（`net.ko` 已先
//!   校验主机名；这里只防越界）。主机名复制进 entry 块的 256 字节栈缓冲并补 NUL，不读 `host` 之外的字节。
//! - 一次 `getaddrinfo(name, NULL, &hints, &res)`：hints 为 `AF_UNSPEC`、`SOCK_STREAM`、flags 0（不设
//!   `AI_ADDRCONFIG`、`AI_V4MAPPED`、`AI_CANONNAME`），服务参数为 NULL，端口由 `net.ko` 写入。
//! - 失败按宿主 EAI 码分类：NONAME／NODATA／ADDRFAMILY → -12 HostNotFound，AGAIN → -13，FAIL → -14，
//!   MEMORY → -15，SYSTEM → -16，其余 → -6 Other（-13..-16 为内部状态，`net.ko` 均公开为 Other，只区分
//!   描述）。失败时宿主未分配链表，不调用 `freeaddrinfo`。
//! - 成功时按链表顺序遍历：只取 AF_INET 与 AF_INET6，跳过 `sin6_scope_id` 非零的 IPv6；每条按
//!   `netLocalAddr` 的 19 字节编码（端口位为 0）写入 `raw[count * 19..]`，与已写入的条目逐字节比较，重复则
//!   不计入（保留第一次出现的位置）；写满 `min(raw_len / 19, 64)` 条即停止遍历。遍历结束恰好调用一次
//!   `freeaddrinfo`。返回条数；一条也不剩（全部被跳过）返回 Unsupported。成功却给出空链表（宿主违约）
//!   时不调用 `freeaddrinfo`（BSD 实现不接受空指针），返回 Other。
//!
//! `struct addrinfo` 的字段偏移取自编译器构建时的 `libc` 结构体定义：glibc 为 `ai_addr` 在前、
//! `ai_canonname` 在后，BSD／macOS 相反。EAI 常量在 glibc 为负、在 macOS 为正：`libc` 未定义
//! `EAI_ADDRFAMILY`（glibc -9，macOS 1），此处按目标系统写出，由 `resolve_tests` 用系统头文件核对。
//! helper 不保留任何指针，不改变数组长度。
//!
//! SPEC-1045：入口检查、主机名复制与 `getaddrinfo` 调用拆成可复用的生成函数，失败分类与链表编码移入
//! 内部函数 `koven.net.resolve_finish`，由 `resolve` 与带时限的 `resolve_timed`（见 [`super::resolve_timed`]）
//! 共用，两者对同一宿主答复写出的结果逐字节相同。

use super::*;
use inkwell::values::BasicValue;

/// 内部状态：宿主答复没有这个名字或没有可用地址；`net.ko` 映射为 `HostNotFound`。
pub(super) const HOST_NOT_FOUND: i32 = -12;
/// 内部状态：EAI_AGAIN（暂时失败）；公开为 Other。
pub(super) const RESOLVE_AGAIN: i32 = -13;
/// 内部状态：EAI_FAIL（名字服务器失败）；公开为 Other。
pub(super) const RESOLVE_FAIL: i32 = -14;
/// 内部状态：EAI_MEMORY；公开为 Other。
pub(super) const RESOLVE_MEMORY: i32 = -15;
/// 内部状态：EAI_SYSTEM（errno 不公开）；公开为 Other。
pub(super) const RESOLVE_SYSTEM: i32 = -16;

/// 主机名上限：253 字节，末尾带一个点时 254 字节（`net.ko` 校验）；栈缓冲另留 NUL。
pub(super) const HOST_LIMIT: u64 = 254;
pub(super) const HOST_BUFFER: u32 = 256;
/// 至多写入的不同地址数。
pub(super) const RESOLVE_LIMIT: u64 = 64;

/// glibc 扩展 `EAI_ADDRFAMILY`；`libc` 只为部分目标定义它。
#[cfg(target_os = "linux")]
pub(super) const EAI_ADDRFAMILY: i32 = -9;
#[cfg(target_os = "macos")]
pub(super) const EAI_ADDRFAMILY: i32 = 1;

/// 宿主 EAI 码到内部状态码；未列出的为 Other。
pub(super) const EAI_TABLE: [(i32, i32); 7] = [
    (libc::EAI_NONAME, HOST_NOT_FOUND),
    (libc::EAI_NODATA, HOST_NOT_FOUND),
    (EAI_ADDRFAMILY, HOST_NOT_FOUND),
    (libc::EAI_AGAIN, RESOLVE_AGAIN),
    (libc::EAI_FAIL, RESOLVE_FAIL),
    (libc::EAI_MEMORY, RESOLVE_MEMORY),
    (libc::EAI_SYSTEM, RESOLVE_SYSTEM),
];

pub(super) const ADDRINFO_SIZE: u32 = std::mem::size_of::<libc::addrinfo>() as u32;
pub(super) const AI_FAMILY: u64 = std::mem::offset_of!(libc::addrinfo, ai_family) as u64;
pub(super) const AI_SOCKTYPE: u64 = std::mem::offset_of!(libc::addrinfo, ai_socktype) as u64;
pub(super) const AI_ADDRLEN: u64 = std::mem::offset_of!(libc::addrinfo, ai_addrlen) as u64;
pub(super) const AI_ADDR: u64 = std::mem::offset_of!(libc::addrinfo, ai_addr) as u64;
pub(super) const AI_NEXT: u64 = std::mem::offset_of!(libc::addrinfo, ai_next) as u64;

impl<'ctx> Natives<'ctx> {
    /// `getaddrinfo` 与 `freeaddrinfo` 的声明（同名声明复用）。
    pub(super) fn addrinfo_functions(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<(FunctionValue<'ctx>, FunctionValue<'ctx>), LlvmAdapterError> {
        let pointer = self.context.ptr_type(AddressSpace::default());
        let getaddrinfo = declare(
            llvm,
            "getaddrinfo",
            self.int.fn_type(
                &[
                    pointer.into(),
                    pointer.into(),
                    pointer.into(),
                    pointer.into(),
                ],
                false,
            ),
        )?;
        let freeaddrinfo = declare(
            llvm,
            "freeaddrinfo",
            self.context.void_type().fn_type(&[pointer.into()], false),
        )?;
        Ok((getaddrinfo, freeaddrinfo))
    }

    /// 参数越界（`raw_len < 19`、`host_len ≤ 0` 或 `host_len > 254`）时为真；`resolve` 与
    /// `resolve_timed` 共用，先于任何宿主调用。
    pub(super) fn resolve_rejected(
        &self,
        b: &Builder<'ctx>,
        host_length: IntValue<'ctx>,
        raw_length: IntValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let long = self.long;
        let raw_short = b.build_int_compare(
            IntPredicate::SLT,
            raw_length,
            long.const_int(ENDPOINT_SIZE, false),
            "raw_short",
        )?;
        let host_empty = b.build_int_compare(
            IntPredicate::SLE,
            host_length,
            long.const_zero(),
            "host_empty",
        )?;
        let host_long = b.build_int_compare(
            IntPredicate::SGT,
            host_length,
            long.const_int(HOST_LIMIT, false),
            "host_long",
        )?;
        let rejected = b.build_or(raw_short, host_empty, "rejected")?;
        Ok(b.build_or(rejected, host_long, "rejected")?)
    }

    /// 把 `host[0..host_len)` 复制到 `name` 并补 NUL（`name` 至少 [`HOST_BUFFER`] 字节，调用方已核对
    /// 长度）。
    pub(super) fn copy_host_name(
        &self,
        b: &Builder<'ctx>,
        name: PointerValue<'ctx>,
        host: PointerValue<'ctx>,
        host_length: IntValue<'ctx>,
    ) -> Result<(), LlvmAdapterError> {
        b.build_memcpy(name, 1, host, 1, host_length)?;
        let terminator = self.dynamic_slot(b, name, host_length, "host_end")?;
        b.build_store(terminator, self.byte.const_zero())?;
        Ok(())
    }

    /// 一次 `getaddrinfo(name, NULL, &hints, list)`：hints 写进调用方 entry 块的 `hints` 缓冲，只设
    /// `AF_UNSPEC` 与 `SOCK_STREAM`；调用前把 `*list` 置空。返回宿主 EAI 码。
    pub(super) fn emit_lookup(
        &self,
        b: &Builder<'ctx>,
        getaddrinfo: FunctionValue<'ctx>,
        name: PointerValue<'ctx>,
        hints: PointerValue<'ctx>,
        list: PointerValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let pointer = self.context.ptr_type(AddressSpace::default());
        let byte = self.byte;
        b.build_store(hints, byte.array_type(ADDRINFO_SIZE).const_zero())?;
        b.build_store(
            self.byte_slot(b, hints, AI_FAMILY)?,
            self.constant(libc::AF_UNSPEC),
        )?;
        b.build_store(
            self.byte_slot(b, hints, AI_SOCKTYPE)?,
            self.constant(libc::SOCK_STREAM),
        )?;
        b.build_store(list, pointer.const_null())?;
        self.call(
            b,
            getaddrinfo,
            &[
                name.into(),
                pointer.const_null().into(),
                hints.into(),
                list.into(),
            ],
            "gai_status",
        )
    }

    /// `i64 koven.net.resolve(ptr host, i64 host_len, ptr raw, i64 raw_len)`：入口检查、一次
    /// `getaddrinfo`，结果交给 `finish`（[`Self::define_resolve_finish`]）编码。
    pub(super) fn define_resolve(
        &self,
        llvm: &LlvmModule<'ctx>,
        finish: FunctionValue<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (long, byte) = (self.long, self.byte);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let (getaddrinfo, _) = self.addrinfo_functions(llvm)?;
        let function = self.function(
            llvm,
            "koven.net.resolve",
            long.fn_type(
                &[pointer.into(), long.into(), pointer.into(), long.into()],
                false,
            ),
        );
        let param = |index: u32| function.get_nth_param(index).expect("resolve parameter");
        let host = param(0).into_pointer_value();
        let host_length = param(1).into_int_value();
        let raw = param(2).into_pointer_value();
        let raw_length = param(3).into_int_value();
        let b = &self.context.create_builder();
        let entry = self.context.append_basic_block(function, "entry");
        let invalid = self.context.append_basic_block(function, "invalid");
        let query = self.context.append_basic_block(function, "query");

        // 参数越界：不调用宿主、不写数组。
        b.position_at_end(entry);
        let name = entry_alloca(b, byte.array_type(HOST_BUFFER), "host_name")?;
        let hints = entry_alloca(b, byte.array_type(ADDRINFO_SIZE), "hints")?;
        let list = entry_alloca(b, pointer, "addrinfo_list")?;
        let rejected = self.resolve_rejected(b, host_length, raw_length)?;
        b.build_conditional_branch(rejected, invalid, query)?;

        b.position_at_end(invalid);
        self.return_status(b, self.constant(INVALID_INPUT))?;

        // 复制主机名并补 NUL，查询后把 EAI 码与链表交给公共编码。
        b.position_at_end(query);
        self.copy_host_name(b, name, host, host_length)?;
        let status = self.emit_lookup(b, getaddrinfo, name, hints, list)?;
        let head = b.build_load(pointer, list, "addrinfo_head")?;
        let result = self.call(
            b,
            finish,
            &[status.into(), head.into(), raw.into(), raw_length.into()],
            "resolved",
        )?;
        b.build_return(Some(&result))?;
        Ok(function)
    }

    /// `i64 koven.net.resolve_finish(i32 status, ptr list, ptr raw, i64 raw_len)`：把一次
    /// `getaddrinfo` 的结果编码进 `raw`（`raw_len ≥ 19` 由调用方保证）。`status ≠ 0` 时按 EAI 表返回，
    /// 不读链表；成功而链表为空时返回 Other，不释放；否则遍历、去重、写入并恰好一次 `freeaddrinfo`。
    /// `resolve` 与 `resolve_timed` 共用，两者对同一宿主答复的结果逐字节相同。
    pub(super) fn define_resolve_finish(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, byte) = (self.int, self.long, self.byte);
        let pointer = self.context.ptr_type(AddressSpace::default());
        let (_, freeaddrinfo) = self.addrinfo_functions(llvm)?;
        let function = self.function(
            llvm,
            "koven.net.resolve_finish",
            long.fn_type(
                &[int.into(), pointer.into(), pointer.into(), long.into()],
                false,
            ),
        );
        let param = |index: u32| function.get_nth_param(index).expect("finish parameter");
        let status = param(0).into_int_value();
        let head = param(1).into_pointer_value();
        let raw = param(2).into_pointer_value();
        let raw_length = param(3).into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let failed = block("lookup_failed");
        let walk = block("walk");
        let visit = block("visit");
        let inspect = block("inspect");
        let not_v4 = block("not_v4");
        let v4 = block("ipv4");
        let v6 = block("ipv6");
        let unscoped = block("unscoped");
        let compare = block("compare");
        let compare_next = block("compare_next");
        let fresh = block("fresh");
        let advance = block("advance");
        let finish = block("finish");
        let found = block("found");
        let skipped = block("all_skipped");
        let other = block("host_empty_list");

        b.position_at_end(entry);
        let cursor = entry_alloca(b, pointer, "addrinfo_cursor")?;
        let count = entry_alloca(b, long, "count")?;
        let index = entry_alloca(b, long, "index")?;
        let record_size = long.const_int(ENDPOINT_SIZE, false);
        let ok = b.build_int_compare(IntPredicate::EQ, status, self.constant(0), "gai_ok")?;
        b.build_conditional_branch(ok, walk, failed)?;

        b.position_at_end(failed);
        let mut mapped = self.constant(OTHER);
        for (code, kind) in EAI_TABLE {
            let hit =
                b.build_int_compare(IntPredicate::EQ, status, self.constant(code), "eai_is")?;
            mapped = b
                .build_select(hit, self.constant(kind), mapped, "eai_status")?
                .into_int_value();
        }
        self.return_status(b, mapped)?;

        // 成功却给出空链表属宿主违约：没有可释放的链表（BSD 的 freeaddrinfo 不接受空指针），直接报 Other。
        b.position_at_end(walk);
        let slots = b.build_int_unsigned_div(raw_length, record_size, "slots")?;
        let limit = long.const_int(RESOLVE_LIMIT, false);
        let over = b.build_int_compare(IntPredicate::UGT, slots, limit, "over_limit")?;
        let capacity = b
            .build_select(over, limit, slots, "capacity")?
            .into_int_value();
        b.build_store(cursor, head)?;
        b.build_store(count, long.const_zero())?;
        let no_list = b.build_is_null(head, "no_list")?;
        b.build_conditional_branch(no_list, other, visit)?;

        // 遍历链表直到空指针或写满。
        b.position_at_end(visit);
        let node = b.build_load(pointer, cursor, "node")?.into_pointer_value();
        let done = b.build_is_null(node, "end_of_list")?;
        b.build_conditional_branch(done, finish, inspect)?;

        b.position_at_end(inspect);
        let family = b
            .build_load(int, self.byte_slot(b, node, AI_FAMILY)?, "ai_family")?
            .into_int_value();
        let address = b
            .build_load(pointer, self.byte_slot(b, node, AI_ADDR)?, "ai_addr")?
            .into_pointer_value();
        let written = b.build_load(long, count, "written")?.into_int_value();
        let offset = b.build_int_mul(written, record_size, "record_offset")?;
        let record = self.dynamic_slot(b, raw, offset, "record")?;
        // 地址为空指针或 `ai_addrlen` 短于该族的 sockaddr 时按「跳过」处理（只在宿主违约时出现）。
        let has_address = b.build_is_not_null(address, "has_address")?;
        let address_length = b
            .build_load(int, self.byte_slot(b, node, AI_ADDRLEN)?, "ai_addrlen")?
            .into_int_value();
        let usable = |family_code: i32, needed: u64, name: &str| {
            let same =
                b.build_int_compare(IntPredicate::EQ, family, self.constant(family_code), name)?;
            let long_enough = b.build_int_compare(
                IntPredicate::UGE,
                address_length,
                int.const_int(needed, false),
                "long_enough",
            )?;
            let take = b.build_and(same, has_address, "take")?;
            b.build_and(take, long_enough, "take")
        };
        let take_v4 = usable(libc::AF_INET, IPV4_SIZE, "is_v4")?;
        b.build_conditional_branch(take_v4, v4, not_v4)?;

        b.position_at_end(not_v4);
        let take_v6 = usable(libc::AF_INET6, IPV6_SIZE, "is_v6")?;
        b.build_conditional_branch(take_v6, v6, advance)?;

        // 候选条目直接写在下一个空位；端口位为 0。sockaddr_in 的地址在偏移 4，sockaddr_in6 在偏移 8，
        // scope id 在偏移 24（同 `emit_raw_address`）。
        let fill = |b: &Builder<'ctx>, version: u64, from: u64, bytes: u64| {
            b.build_store(record, byte.const_int(version, false))?;
            b.build_store(self.byte_slot(b, record, 1)?, byte.const_zero())?;
            b.build_store(self.byte_slot(b, record, 2)?, byte.const_zero())?;
            b.build_memcpy(
                self.byte_slot(b, record, 3)?,
                1,
                self.byte_slot(b, address, from)?,
                1,
                long.const_int(bytes, false),
            )?;
            if bytes == 4 {
                // IPv4 条目的地址后缀清零，使逐字节去重与旧内容无关。
                b.build_memset(
                    self.byte_slot(b, record, 7)?,
                    1,
                    byte.const_zero(),
                    long.const_int(ENDPOINT_SIZE - 7, false),
                )?;
            }
            b.build_store(index, long.const_zero())?;
            b.build_unconditional_branch(compare)?;
            Ok::<_, LlvmAdapterError>(())
        };

        b.position_at_end(v4);
        fill(b, 4, 4, 4)?;

        b.position_at_end(v6);
        let scope = b
            .build_load(int, self.byte_slot(b, address, 24)?, "scope")?
            .into_int_value();
        let has_scope =
            b.build_int_compare(IntPredicate::NE, scope, self.constant(0), "has_scope")?;
        b.build_conditional_branch(has_scope, advance, unscoped)?;
        b.position_at_end(unscoped);
        fill(b, 6, 8, 16)?;

        // 与已写入的条目逐个比较；相同则丢弃候选（不计数，空位留给下一条）。
        b.position_at_end(compare);
        let probe = b.build_load(long, index, "probe")?.into_int_value();
        let exhausted = b.build_int_compare(IntPredicate::UGE, probe, written, "compared_all")?;
        b.build_conditional_branch(exhausted, fresh, compare_next)?;

        b.position_at_end(compare_next);
        let earlier = self.dynamic_slot(
            b,
            raw,
            b.build_int_mul(probe, record_size, "earlier_offset")?,
            "earlier",
        )?;
        let same = self.same_record(b, earlier, record)?;
        b.build_store(
            index,
            b.build_int_add(probe, long.const_int(1, false), "probe_next")?,
        )?;
        b.build_conditional_branch(same, advance, compare)?;

        b.position_at_end(fresh);
        let counted = b.build_int_add(written, long.const_int(1, false), "counted")?;
        b.build_store(count, counted)?;
        let full = b.build_int_compare(IntPredicate::UGE, counted, capacity, "full")?;
        b.build_conditional_branch(full, finish, advance)?;

        b.position_at_end(advance);
        let next = b.build_load(pointer, self.byte_slot(b, node, AI_NEXT)?, "ai_next")?;
        b.build_store(cursor, next)?;
        b.build_unconditional_branch(visit)?;

        // 恰好一次 freeaddrinfo，再按结果返回。
        b.position_at_end(finish);
        b.build_call(freeaddrinfo, &[head.into()], "")?;
        let total = b.build_load(long, count, "total")?.into_int_value();
        let any = b.build_int_compare(IntPredicate::SGT, total, long.const_zero(), "any")?;
        // 一条也没留下：链表非空而全部被跳过（带 scope 的 IPv6 或非 IP 族）。
        b.build_conditional_branch(any, found, skipped)?;

        b.position_at_end(found);
        b.build_return(Some(&total))?;

        b.position_at_end(skipped);
        self.return_status(b, self.constant(UNSUPPORTED))?;

        b.position_at_end(other);
        self.return_status(b, self.constant(OTHER))?;
        Ok(function)
    }

    /// `base + offset`（运行期偏移）处的字节指针；调用方保证在所属缓冲区内。
    fn dynamic_slot(
        &self,
        b: &Builder<'ctx>,
        base: PointerValue<'ctx>,
        offset: IntValue<'ctx>,
        name: &str,
    ) -> Result<PointerValue<'ctx>, LlvmAdapterError> {
        // SAFETY: `host_end` is at most HOST_LIMIT inside the HOST_BUFFER alloca; record offsets are
        // below capacity * ENDPOINT_SIZE ≤ raw_len, which the caller's array length bounds.
        Ok(unsafe { b.build_in_bounds_gep(self.byte, base, &[offset], name)? })
    }

    /// 两个 19 字节条目逐字节相等（按 8 + 8 + 2 + 1 字节分段比较，按字节对齐读取）。
    fn same_record(
        &self,
        b: &Builder<'ctx>,
        left: PointerValue<'ctx>,
        right: PointerValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let mut equal = self.context.bool_type().const_int(1, false);
        for (offset, ty) in [
            (0, self.long),
            (8, self.long),
            (16, self.context.i16_type()),
            (18, self.byte),
        ] {
            let load = |pointer, name| -> Result<IntValue<'ctx>, LlvmAdapterError> {
                let value = b.build_load(ty, self.byte_slot(b, pointer, offset)?, name)?;
                value
                    .as_instruction_value()
                    .expect("load")
                    .set_alignment(1)
                    .map_err(|error| LlvmAdapterError::Build(error.to_string()))?;
                Ok(value.into_int_value())
            };
            let a = load(left, "earlier_part")?;
            let c = load(right, "record_part")?;
            let part = b.build_int_compare(IntPredicate::EQ, a, c, "part_equal")?;
            equal = b.build_and(equal, part, "record_equal")?;
        }
        Ok(equal)
    }
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;
