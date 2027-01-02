//! STD-MAP：只读 `FileMapping`（`PROT_READ | MAP_PRIVATE`）的宿主 helper。
//!
//! 安全性边界：
//! - 只映射普通文件（目录返回 `-11`，非普通文件返回 `-10`，负文件大小返回 `-8`）。
//! - 零字节文件不调用 `mmap`（POSIX `mmap` 对长度 0 返回 `EINVAL`），仅分配空句柄。
//! - `SIGBUS` 语义：不安装全局信号处理器；映射期间底层文件若被外部截断或删除，访问缺失页
//!   属于未受控宿主行为，由 Koven 文档明确告知调用方。
//! - 不暴露 `PROT_WRITE`、`MAP_SHARED` 或裸指针给 Koven 代码。

use super::directory::STAT_SIZE;
use super::*;

const INVALID_INPUT: i32 = -10;
const IS_DIRECTORY: i32 = -11;
const NEGATIVE_SIZE: i32 = -8;

impl<'ctx> Natives<'ctx> {
    pub(super) fn define_mapping_open(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let fstat = self.declare_fstat(llvm)?;
        let mmap = declare(
            llvm,
            "mmap",
            pointer.fn_type(
                &[
                    pointer.into(),
                    size.into(),
                    int.into(),
                    int.into(),
                    int.into(),
                    long.into(),
                ],
                false,
            ),
        )?;
        let function = self.function(
            llvm,
            "koven.file.mapping_open",
            long.fn_type(&[pointer.into(), size.into()], false),
        );
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let path_length = function
            .get_nth_param(1)
            .expect("path length")
            .into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let out_of_memory = block("out_of_memory");
        let stat_failed = block("stat_failed");
        let examined = block("examined");
        let is_dir = block("is_dir");
        let check_reg = block("check_reg");
        let not_reg = block("not_reg");
        let check_size = block("check_size");
        let bad_size = block("bad_size");
        let alloc_slot = block("alloc_slot");
        let slot_failed = block("slot_failed");
        let check_empty = block("check_empty");
        let empty = block("empty");
        let do_mmap = block("do_mmap");
        let mmap_failed = block("mmap_failed");
        let mmap_ok = block("mmap_ok");

        b.position_at_end(entry);
        let stat_buffer =
            b.build_alloca(long.array_type(STAT_SIZE.div_ceil(8) as u32), "stat_buffer")?;
        let ret = |b: &Builder<'ctx>, status: IntValue<'ctx>| self.return_status(b, status);
        let c_path = self.c_path(b, function, path, path_length, out_of_memory)?;
        // 使用 O_NONBLOCK 避免无写端 FIFO 在 open 阶段永久阻塞；随后仍由同句柄 fstat 拒绝非普通文件。
        let descriptor =
            self.open_path(b, function, c_path, libc::O_RDONLY | libc::O_NONBLOCK, &ret)?;

        let stat_status = self
            .call(
                b,
                fstat,
                &[descriptor.into(), stat_buffer.into()],
                "stat_status",
            )?
            .into_int_value();
        let stat_error = b.build_int_compare(
            IntPredicate::NE,
            stat_status,
            self.constant(0),
            "stat_error",
        )?;
        b.build_conditional_branch(stat_error, stat_failed, examined)?;

        b.position_at_end(stat_failed);
        let status = self.classify(b, self.errno_value(b)?)?;
        self.call(b, self.close, &[descriptor.into()], "close_after_stat")?;
        ret(b, status)?;

        b.position_at_end(examined);
        let format = self.stat_format(b, stat_buffer)?;
        let dir_cond = b.build_int_compare(
            IntPredicate::EQ,
            format,
            format.get_type().const_int(libc::S_IFDIR as u64, false),
            "is_directory",
        )?;
        b.build_conditional_branch(dir_cond, is_dir, check_reg)?;

        b.position_at_end(is_dir);
        self.call(b, self.close, &[descriptor.into()], "close_dir")?;
        ret(b, self.constant(IS_DIRECTORY))?;

        b.position_at_end(check_reg);
        let reg_cond = b.build_int_compare(
            IntPredicate::EQ,
            format,
            format.get_type().const_int(libc::S_IFREG as u64, false),
            "is_regular",
        )?;
        b.build_conditional_branch(reg_cond, check_size, not_reg)?;

        b.position_at_end(not_reg);
        self.call(b, self.close, &[descriptor.into()], "close_non_reg")?;
        ret(b, self.constant(INVALID_INPUT))?;

        b.position_at_end(check_size);
        let file_size = self.stat_file_size(b, stat_buffer)?;
        let neg_cond =
            b.build_int_compare(IntPredicate::SLT, file_size, long.const_zero(), "neg_size")?;
        b.build_conditional_branch(neg_cond, bad_size, alloc_slot)?;

        b.position_at_end(bad_size);
        self.call(b, self.close, &[descriptor.into()], "close_bad_size")?;
        ret(b, self.constant(NEGATIVE_SIZE))?;

        b.position_at_end(alloc_slot);
        let slot = self
            .call(
                b,
                self.malloc,
                &[size.const_int(16, false).into()],
                "mapping_slot",
            )?
            .into_pointer_value();
        b.build_conditional_branch(
            b.build_is_null(slot, "slot_null")?,
            slot_failed,
            check_empty,
        )?;

        b.position_at_end(slot_failed);
        self.call(b, self.close, &[descriptor.into()], "close_slot_failed")?;
        ret(b, self.constant(ALLOCATION_FAILED))?;

        b.position_at_end(check_empty);
        let zero_cond =
            b.build_int_compare(IntPredicate::EQ, file_size, long.const_zero(), "is_empty")?;
        b.build_conditional_branch(zero_cond, empty, do_mmap)?;

        b.position_at_end(empty);
        self.call(b, self.close, &[descriptor.into()], "close_empty")?;
        b.build_store(slot, pointer.const_null())?;
        // SAFETY: slot is a 16-byte allocation; offset 8 holds the i64 length.
        let len_slot_empty =
            unsafe { b.build_in_bounds_gep(long, slot, &[size.const_int(1, false)], "len_slot")? };
        b.build_store(len_slot_empty, long.const_zero())?;
        let empty_addr = b.build_ptr_to_int(slot, long, "slot_addr")?;
        b.build_return(Some(&empty_addr))?;

        b.position_at_end(do_mmap);
        let map_len = b.build_int_truncate_or_bit_cast(file_size, size, "map_len")?;
        let mapped = self
            .call(
                b,
                mmap,
                &[
                    pointer.const_null().into(),
                    map_len.into(),
                    self.constant(libc::PROT_READ).into(),
                    self.constant(libc::MAP_PRIVATE).into(),
                    descriptor.into(),
                    long.const_zero().into(),
                ],
                "mapped",
            )?
            .into_pointer_value();
        let mapped_int = b.build_ptr_to_int(mapped, long, "mapped_int")?;
        let failed_val = long.const_int(libc::MAP_FAILED as isize as i64 as u64, true);
        let failed_cond =
            b.build_int_compare(IntPredicate::EQ, mapped_int, failed_val, "mmap_is_failed")?;
        b.build_conditional_branch(failed_cond, mmap_failed, mmap_ok)?;

        b.position_at_end(mmap_failed);
        let map_status = self.classify(b, self.errno_value(b)?)?;
        self.call(b, self.close, &[descriptor.into()], "close_mmap_failed")?;
        self.call_void(b, self.free, &[slot.into()])?;
        ret(b, map_status)?;

        b.position_at_end(mmap_ok);
        self.call(b, self.close, &[descriptor.into()], "close_after_mmap")?;
        b.build_store(slot, mapped)?;
        // SAFETY: slot is a 16-byte allocation; offset 8 holds the i64 length.
        let len_slot =
            unsafe { b.build_in_bounds_gep(long, slot, &[size.const_int(1, false)], "len_slot")? };
        b.build_store(len_slot, file_size)?;
        let slot_addr = b.build_ptr_to_int(slot, long, "slot_addr")?;
        b.build_return(Some(&slot_addr))?;

        b.position_at_end(out_of_memory);
        ret(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    pub(super) fn define_mapping_size(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (long, size, pointer) = (self.long, self.size, self.pointer);
        let function = self.function(
            llvm,
            "koven.file.mapping_size",
            long.fn_type(&[long.into()], false),
        );
        let slot_addr = function.get_nth_param(0).expect("slot").into_int_value();
        let b = &self.context.create_builder();
        b.position_at_end(self.context.append_basic_block(function, "entry"));
        let slot = b.build_int_to_ptr(slot_addr, pointer, "slot")?;
        // SAFETY: slot is a valid 16-byte mapping control block; offset 8 holds the i64 length.
        let len_slot =
            unsafe { b.build_in_bounds_gep(long, slot, &[size.const_int(1, false)], "len_slot")? };
        let length = b.build_load(long, len_slot, "length")?.into_int_value();
        b.build_return(Some(&length))?;
        Ok(function)
    }

    pub(super) fn define_mapping_read_slice(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let i8 = self.context.i8_type();
        let function = self.function(
            llvm,
            "koven.file.mapping_read_slice",
            long.fn_type(&[long.into(), long.into(), int.into()], false),
        );
        let slot_addr = function.get_nth_param(0).expect("slot").into_int_value();
        let offset = function.get_nth_param(1).expect("offset").into_int_value();
        let count = function.get_nth_param(2).expect("count").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let invalid = block("invalid");
        let check_bounds = block("check_bounds");
        let alloc = block("alloc");
        let no_buffer = block("no_buffer");
        let copy = block("copy");
        let empty = block("empty");
        let done = block("done");

        b.position_at_end(entry);
        let neg_off =
            b.build_int_compare(IntPredicate::SLT, offset, long.const_zero(), "neg_off")?;
        let neg_cnt = b.build_int_compare(IntPredicate::SLT, count, int.const_zero(), "neg_cnt")?;
        let bad_sign = b.build_or(neg_off, neg_cnt, "bad_sign")?;
        b.build_conditional_branch(bad_sign, invalid, check_bounds)?;

        b.position_at_end(invalid);
        self.return_status(b, self.constant(INVALID_INPUT))?;

        b.position_at_end(check_bounds);
        let slot = b.build_int_to_ptr(slot_addr, pointer, "slot")?;
        // SAFETY: slot is a valid 16-byte mapping control block.
        let len_slot =
            unsafe { b.build_in_bounds_gep(long, slot, &[size.const_int(1, false)], "len_slot")? };
        let length = b.build_load(long, len_slot, "length")?.into_int_value();
        let off_gt = b.build_int_compare(IntPredicate::SGT, offset, length, "off_gt")?;
        let rem = b.build_int_sub(length, offset, "rem")?;
        let count_long = b.build_int_z_extend(count, long, "count_long")?;
        let cnt_gt = b.build_int_compare(IntPredicate::SGT, count_long, rem, "cnt_gt")?;
        let oob = b.build_or(off_gt, cnt_gt, "oob")?;
        b.build_conditional_branch(oob, invalid, alloc)?;

        b.position_at_end(alloc);
        let count_sz = b.build_int_z_extend(count, size, "count_sz")?;
        let alloc_sz = b
            .build_select(
                b.build_int_compare(IntPredicate::EQ, count_sz, size.const_zero(), "is_zero")?,
                size.const_int(1, false),
                count_sz,
                "alloc_sz",
            )?
            .into_int_value();
        let data = self
            .call(b, self.malloc, &[alloc_sz.into()], "slice_buf")?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(data, "buf_null")?, no_buffer, copy)?;

        b.position_at_end(no_buffer);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;

        b.position_at_end(copy);
        let is_zero =
            b.build_int_compare(IntPredicate::EQ, count_sz, size.const_zero(), "zero_cp")?;
        b.build_conditional_branch(is_zero, empty, done)?;

        b.position_at_end(empty);
        self.return_buffer_handle(b, function, data, size.const_zero())?;

        b.position_at_end(done);
        let base = b.build_load(pointer, slot, "base")?.into_pointer_value();
        let off_sz = b.build_int_truncate_or_bit_cast(offset, size, "off_sz")?;
        // SAFETY: bounds checked above (0 <= offset <= offset + count <= length).
        let src = unsafe { b.build_in_bounds_gep(i8, base, &[off_sz], "src")? };
        self.call(
            b,
            self.memcpy,
            &[data.into(), src.into(), count_sz.into()],
            "copy_slice",
        )?;
        self.return_buffer_handle(b, function, data, count_sz)?;
        Ok(function)
    }

    pub(super) fn define_mapping_close(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let munmap = declare(
            llvm,
            "munmap",
            int.fn_type(&[pointer.into(), size.into()], false),
        )?;
        let function = self.function(
            llvm,
            "koven.file.mapping_close",
            int.fn_type(&[long.into()], false),
        );
        let slot_addr = function.get_nth_param(0).expect("slot").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let do_unmap = block("do_unmap");
        let unmap_failed = block("unmap_failed");
        let cleanup = block("cleanup");

        b.position_at_end(entry);
        let slot = b.build_int_to_ptr(slot_addr, pointer, "slot")?;
        let base = b.build_load(pointer, slot, "base")?.into_pointer_value();
        // SAFETY: slot is a valid 16-byte mapping control block.
        let len_slot =
            unsafe { b.build_in_bounds_gep(long, slot, &[size.const_int(1, false)], "len_slot")? };
        let length = b.build_load(long, len_slot, "length")?.into_int_value();
        let non_empty =
            b.build_int_compare(IntPredicate::SGT, length, long.const_zero(), "non_empty")?;
        let non_null = b.build_int_compare(
            IntPredicate::NE,
            b.build_ptr_to_int(base, long, "base_int")?,
            long.const_zero(),
            "non_null",
        )?;
        let should_unmap = b.build_and(non_empty, non_null, "should_unmap")?;
        b.build_conditional_branch(should_unmap, do_unmap, cleanup)?;

        b.position_at_end(do_unmap);
        let len_sz = b.build_int_truncate_or_bit_cast(length, size, "len_sz")?;
        let rc = self
            .call(b, munmap, &[base.into(), len_sz.into()], "munmap_rc")?
            .into_int_value();
        let err = b.build_int_compare(IntPredicate::NE, rc, self.constant(0), "unmap_err")?;
        b.build_conditional_branch(err, unmap_failed, cleanup)?;

        b.position_at_end(unmap_failed);
        let status = self.classify(b, self.errno_value(b)?)?;
        self.call_void(b, self.free, &[slot.into()])?;
        b.build_return(Some(&status))?;

        b.position_at_end(cleanup);
        self.call_void(b, self.free, &[slot.into()])?;
        b.build_return(Some(&self.constant(0)))?;
        Ok(function)
    }
}
