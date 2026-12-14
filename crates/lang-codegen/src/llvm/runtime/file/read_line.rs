//! SPEC-0942：`koven.io.stdin.readLine` 的宿主 helper（Guide 13 标准流与便利文件）。
//!
//! 无库缓冲：每次 `read(0, &byte, 1)`，只消费到终止符 LF 为止，不预读下一行。
//! 成功返回与 `load` 相同布局的句柄（`{ i64 size, ptr data }`），由同一组
//! `size`/`byte`/`release` 读取与释放。失败返回负码：宿主错误按 `classify`，
//! 超过 maxBytes 为 -4，EOF 前没有任何字节为 -7，分配失败为 -6。
//! 上限只计终止符之前的字节：缓冲最多 `limit + 1` 字节，多出的一字节只能是随后
//! 遇到 LF 时去除的 CR；否则立即判为超限，不再继续读取。

use super::*;

/// EOF 前没有读到任何字节；Koven 侧据此返回 `Ok(null)`。
const END_OF_INPUT: i32 = -7;
/// 行缓冲初始容量；随后倍增，至多 `limit + 1`。
const LINE_INITIAL_CAPACITY: u64 = 128;
const LINE_FEED: u64 = b'\n' as u64;
const CARRIAGE_RETURN: u64 = b'\r' as u64;

impl<'ctx> Natives<'ctx> {
    /// `i64 koven.stdin.read_line(i32 limit)`；调用方保证 `limit >= 0`。
    pub(super) fn define_read_line(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let byte_type = self.context.i8_type();
        let function = self.function(
            llvm,
            "koven.stdin.read_line",
            long.fn_type(&[int.into()], false),
        );
        let limit = function.get_nth_param(0).expect("limit").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let ret = |b: &Builder<'ctx>, status: IntValue<'ctx>| -> Result<(), LlvmAdapterError> {
            let wide = b.build_int_s_extend(status, long, "status")?;
            b.build_return(Some(&wide))?;
            Ok(())
        };

        let entry = block("entry");
        b.position_at_end(entry);
        let scratch = b.build_alloca(byte_type, "scratch")?;
        let limit = b.build_int_z_extend(limit, size, "limit")?;
        let wanted = b.build_int_add(limit, size.const_int(1, false), "wanted")?;
        let small = b.build_int_compare(
            IntPredicate::ULT,
            wanted,
            size.const_int(LINE_INITIAL_CAPACITY, false),
            "small",
        )?;
        let initial = b
            .build_select(
                small,
                wanted,
                size.const_int(LINE_INITIAL_CAPACITY, false),
                "initial",
            )?
            .into_int_value();
        let buffer = self
            .call(b, self.malloc, &[initial.into()], "buffer")?
            .into_pointer_value();
        let start = block("start");
        let no_buffer = block("no_buffer");
        b.build_conditional_branch(b.build_is_null(buffer, "buffer_failed")?, no_buffer, start)?;
        b.position_at_end(no_buffer);
        ret(b, self.constant(ALLOCATION_FAILED))?;

        let head = block("read_loop");
        let got = block("got_byte");
        let no_progress = block("no_progress");
        let read_errno = block("read_errno");
        let read_failed = block("read_failed");
        let append = block("append");
        let ensure = block("ensure_capacity");
        let grow = block("grow");
        let grow_failed = block("grow_failed");
        let store = block("store_byte");
        let line_end = block("line_end");
        let eof = block("eof");
        let empty = block("empty");
        let check_length = block("check_length");
        let over_limit = block("over_limit");
        let finish = block("finish");
        let no_handle = block("no_handle");
        let store_handle = block("store_handle");

        b.position_at_end(start);
        b.build_unconditional_branch(head)?;

        // 循环头：已存字节数、容量与缓冲。
        b.position_at_end(head);
        let filled = b.build_phi(size, "filled")?;
        let capacity = b.build_phi(size, "capacity")?;
        let data = b.build_phi(pointer, "data")?;
        filled.add_incoming(&[(&size.const_zero(), start)]);
        capacity.add_incoming(&[(&initial, start)]);
        data.add_incoming(&[(&buffer, start)]);
        let filled_value = filled.as_basic_value().into_int_value();
        let capacity_value = capacity.as_basic_value().into_int_value();
        let data_value = data.as_basic_value().into_pointer_value();
        let count = self
            .call(
                b,
                self.read,
                &[
                    int.const_zero().into(),
                    scratch.into(),
                    size.const_int(1, false).into(),
                ],
                "count",
            )?
            .into_int_value();
        let positive = b.build_int_compare(IntPredicate::SGT, count, size.const_zero(), "got")?;
        b.build_conditional_branch(positive, got, no_progress)?;

        b.position_at_end(no_progress);
        let failed = b.build_int_compare(IntPredicate::SLT, count, size.const_zero(), "failed")?;
        b.build_conditional_branch(failed, read_errno, eof)?;

        // EINTR 无进展，重试；其余错误按分类返回。
        b.position_at_end(read_errno);
        let errno = self.errno_value(b)?;
        let interrupted =
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(libc::EINTR), "eintr")?;
        filled.add_incoming(&[(&filled_value, read_errno)]);
        capacity.add_incoming(&[(&capacity_value, read_errno)]);
        data.add_incoming(&[(&data_value, read_errno)]);
        b.build_conditional_branch(interrupted, head, read_failed)?;

        b.position_at_end(read_failed);
        let status = self.classify(b, errno)?;
        self.call_void(b, self.free, &[data_value.into()])?;
        ret(b, status)?;

        b.position_at_end(got);
        let byte = b.build_load(byte_type, scratch, "byte")?.into_int_value();
        let is_line_feed = b.build_int_compare(
            IntPredicate::EQ,
            byte,
            byte_type.const_int(LINE_FEED, false),
            "is_lf",
        )?;
        b.build_conditional_branch(is_line_feed, line_end, append)?;

        // 缓冲已有 limit + 1 字节（末字节是 CR）时，下一个非 LF 字节使本行超限。
        b.position_at_end(append);
        let saturated = b.build_int_compare(IntPredicate::EQ, filled_value, wanted, "saturated")?;
        b.build_conditional_branch(saturated, over_limit, ensure)?;

        b.position_at_end(ensure);
        let is_full =
            b.build_int_compare(IntPredicate::EQ, filled_value, capacity_value, "is_full")?;
        b.build_conditional_branch(is_full, grow, store)?;

        b.position_at_end(grow);
        let doubled = b.build_int_mul(capacity_value, size.const_int(2, false), "doubled")?;
        let fits = b.build_int_compare(IntPredicate::ULT, doubled, wanted, "fits")?;
        let next_capacity = b
            .build_select(fits, doubled, wanted, "next_capacity")?
            .into_int_value();
        let grown = self
            .call(
                b,
                self.realloc,
                &[data_value.into(), next_capacity.into()],
                "grown",
            )?
            .into_pointer_value();
        let grown_ok = block("grown");
        b.build_conditional_branch(b.build_is_null(grown, "grow_null")?, grow_failed, grown_ok)?;
        b.position_at_end(grown_ok);
        b.build_unconditional_branch(store)?;

        b.position_at_end(grow_failed);
        self.call_void(b, self.free, &[data_value.into()])?;
        ret(b, self.constant(ALLOCATION_FAILED))?;

        b.position_at_end(store);
        let store_capacity = b.build_phi(size, "store_capacity")?;
        let store_data = b.build_phi(pointer, "store_data")?;
        store_capacity.add_incoming(&[(&capacity_value, ensure), (&next_capacity, grown_ok)]);
        store_data.add_incoming(&[(&data_value, ensure), (&grown, grown_ok)]);
        let store_capacity = store_capacity.as_basic_value().into_int_value();
        let store_data = store_data.as_basic_value().into_pointer_value();
        // SAFETY: filled < capacity, so the slot is inside the allocation.
        let slot =
            unsafe { b.build_in_bounds_gep(byte_type, store_data, &[filled_value], "slot")? };
        b.build_store(slot, byte)?;
        let next_filled = b.build_int_add(filled_value, size.const_int(1, false), "next_filled")?;
        // 到达 limit + 1 字节只在末字节为 CR 时暂时允许（可能是 CRLF 的一部分）。
        let reached = b.build_int_compare(IntPredicate::EQ, next_filled, wanted, "reached")?;
        let not_carriage_return = b.build_int_compare(
            IntPredicate::NE,
            byte,
            byte_type.const_int(CARRIAGE_RETURN, false),
            "not_cr",
        )?;
        let exceeded = b.build_and(reached, not_carriage_return, "exceeded")?;
        filled.add_incoming(&[(&next_filled, store)]);
        capacity.add_incoming(&[(&store_capacity, store)]);
        data.add_incoming(&[(&store_data, store)]);
        b.build_conditional_branch(exceeded, over_limit, head)?;

        // LF：去掉紧邻的 CR（CRLF），再检查长度。
        b.position_at_end(line_end);
        let has_bytes = b.build_int_compare(
            IntPredicate::UGT,
            filled_value,
            size.const_zero(),
            "has_bytes",
        )?;
        let last_index = b.build_select(
            has_bytes,
            b.build_int_sub(filled_value, size.const_int(1, false), "last")?,
            size.const_zero(),
            "last_index",
        )?;
        let strip_carriage_return = block("strip_cr_check");
        b.build_conditional_branch(has_bytes, strip_carriage_return, check_length)?;
        b.position_at_end(strip_carriage_return);
        let last_index = last_index.into_int_value();
        // SAFETY: filled > 0 on this path, so last_index < filled <= capacity.
        let last_slot =
            unsafe { b.build_in_bounds_gep(byte_type, data_value, &[last_index], "last_slot")? };
        let last = b
            .build_load(byte_type, last_slot, "last_byte")?
            .into_int_value();
        let ends_with_carriage_return = b.build_int_compare(
            IntPredicate::EQ,
            last,
            byte_type.const_int(CARRIAGE_RETURN, false),
            "ends_cr",
        )?;
        let stripped = b
            .build_select(
                ends_with_carriage_return,
                last_index,
                filled_value,
                "stripped",
            )?
            .into_int_value();
        b.build_unconditional_branch(check_length)?;

        // EOF：没有任何字节为 null；否则剩余字节仍为一行（孤立 CR 计入内容）。
        b.position_at_end(eof);
        let nothing =
            b.build_int_compare(IntPredicate::EQ, filled_value, size.const_zero(), "nothing")?;
        b.build_conditional_branch(nothing, empty, check_length)?;
        b.position_at_end(empty);
        self.call_void(b, self.free, &[data_value.into()])?;
        ret(b, self.constant(END_OF_INPUT))?;

        b.position_at_end(check_length);
        let length = b.build_phi(size, "length")?;
        length.add_incoming(&[
            (&filled_value, line_end),
            (&stripped, strip_carriage_return),
            (&filled_value, eof),
        ]);
        let length = length.as_basic_value().into_int_value();
        let too_long = b.build_int_compare(IntPredicate::UGT, length, limit, "too_long")?;
        b.build_conditional_branch(too_long, over_limit, finish)?;

        b.position_at_end(over_limit);
        let over_data = b.build_phi(pointer, "over_data")?;
        over_data.add_incoming(&[
            (&data_value, append),
            (&store_data, store),
            (&data_value, check_length),
        ]);
        self.call_void(b, self.free, &[over_data.as_basic_value().into()])?;
        ret(b, self.constant(OVER_LIMIT))?;

        b.position_at_end(finish);
        let handle = self
            .call(
                b,
                self.malloc,
                &[size.const_int(16, false).into()],
                "handle",
            )?
            .into_pointer_value();
        b.build_conditional_branch(
            b.build_is_null(handle, "handle_failed")?,
            no_handle,
            store_handle,
        )?;
        b.position_at_end(no_handle);
        self.call_void(b, self.free, &[data_value.into()])?;
        ret(b, self.constant(ALLOCATION_FAILED))?;
        b.position_at_end(store_handle);
        b.build_store(handle, length)?;
        let data_slot = self.data_slot(b, handle)?;
        b.build_store(data_slot, data_value)?;
        let address = b.build_ptr_to_int(handle, long, "handle_address")?;
        b.build_return(Some(&address))?;
        Ok(function)
    }
}
