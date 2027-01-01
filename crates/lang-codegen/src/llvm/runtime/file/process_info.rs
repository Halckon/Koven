//! SPEC-1600：进程调用名与当前工作目录。
//!
//! - `koven.process.argc`／`koven.process.argv`：internal 全局，初值 0／null。只有程序调用
//!   `processInfo` 时，native `main` wrapper 才在入口把宿主 argc／argv 存入（见
//!   `string/entry.rs`）；否则保持初值，调用名即「不存在」。宿主数组不复制、不修改。
//! - `i64 koven.system.process_info(i32 selector)`：selector 0 复制 argv[0] 到
//!   `{ i64 size, ptr data }` 句柄，argc 不为正、argv 或 argv[0] 为空指针时返回
//!   [`END_OF_INPUT`]；其他 selector 以从 4096 字节起倍增的缓冲调用 `getcwd`，ERANGE 时扩容，
//!   其余失败按宿主原因表分类。结果超过 Koven `Int` 可表示的字节数时返回 [`HOST_LIMIT`]；
//!   分配失败返回 [`ALLOCATION_FAILED`]。UTF-8 校验在 Koven 侧。

use super::*;

/// wrapper 写入的宿主 argc（i32）。
pub(in crate::llvm) const PROCESS_ARGC: &str = "koven.process.argc";
/// wrapper 写入的宿主 argv（ptr）。
pub(in crate::llvm) const PROCESS_ARGV: &str = "koven.process.argv";
/// 调用名不存在；与 EOF、未设置的环境变量同码，Koven 侧据此返回 `Ok(null)`。
const ABSENT: i32 = -7;
/// `getcwd` 的初始缓冲字节数。
const INITIAL_DIRECTORY_CAPACITY: u64 = 4096;
/// 结果字节数上限：Koven `String` 与句柄大小都是 `Int`。
const MAX_RESULT_BYTES: u64 = i32::MAX as u64;

impl<'ctx> Natives<'ctx> {
    /// 定义两全局（已存在则复用）与 `koven.system.process_info`。
    pub(super) fn define_process_info(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let argc = llvm.get_global(PROCESS_ARGC).unwrap_or_else(|| {
            let global = llvm.add_global(int, None, PROCESS_ARGC);
            global.set_linkage(Linkage::Internal);
            global.set_initializer(&int.const_zero());
            global
        });
        let argv = llvm.get_global(PROCESS_ARGV).unwrap_or_else(|| {
            let global = llvm.add_global(pointer, None, PROCESS_ARGV);
            global.set_linkage(Linkage::Internal);
            global.set_initializer(&pointer.const_null());
            global
        });
        let strlen = declare(llvm, "strlen", size.fn_type(&[pointer.into()], false))?;
        let getcwd = declare(
            llvm,
            "getcwd",
            pointer.fn_type(&[pointer.into(), size.into()], false),
        )?;
        let function = self.function(
            llvm,
            "koven.system.process_info",
            long.fn_type(&[int.into()], false),
        );
        let selector = function
            .get_nth_param(0)
            .expect("selector")
            .into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let name_query = block("invocation_name");
        let name_present = block("name_present");
        let name_item = block("name_item");
        let name_copy = block("name_copy");
        let absent = block("absent");
        let too_long = block("too_long");
        let out_of_memory = block("out_of_memory");
        let directory = block("directory");
        let attempt = block("attempt");
        let allocated = block("allocated");
        let found = block("found");
        let found_fits = block("found_fits");
        let failed = block("failed");
        let grow = block("grow");
        let classify = block("classify");

        b.position_at_end(entry);
        let is_name =
            b.build_int_compare(IntPredicate::EQ, selector, int.const_zero(), "is_name")?;
        b.build_conditional_branch(is_name, name_query, directory)?;

        // argv[0]：argc 不为正或 argv 为空指针即不存在。
        b.position_at_end(name_query);
        let count = b
            .build_load(int, argc.as_pointer_value(), "argc")?
            .into_int_value();
        let vector = b
            .build_load(pointer, argv.as_pointer_value(), "argv")?
            .into_pointer_value();
        let positive =
            b.build_int_compare(IntPredicate::SGT, count, int.const_zero(), "argc_positive")?;
        let has_vector = b.build_is_not_null(vector, "argv_present")?;
        let present = b.build_and(positive, has_vector, "name_available")?;
        b.build_conditional_branch(present, name_present, absent)?;
        b.position_at_end(name_present);
        let item = b.build_load(pointer, vector, "argv0")?.into_pointer_value();
        b.build_conditional_branch(b.build_is_null(item, "argv0_null")?, absent, name_item)?;
        b.position_at_end(name_item);
        let length = self
            .call(b, strlen, &[item.into()], "name_length")?
            .into_int_value();
        let over = b.build_int_compare(
            IntPredicate::UGT,
            length,
            size.const_int(MAX_RESULT_BYTES, false),
            "name_too_long",
        )?;
        b.build_conditional_branch(over, too_long, name_copy)?;
        b.position_at_end(name_copy);
        // 空串也分配至少 1 字节，使句柄的数据指针非空。
        let allocation = b.build_int_add(length, size.const_int(1, false), "name_allocation")?;
        let data = self
            .call(b, self.malloc, &[allocation.into()], "name_data")?
            .into_pointer_value();
        let copy = block("name_store");
        b.build_conditional_branch(
            b.build_is_null(data, "name_alloc_failed")?,
            out_of_memory,
            copy,
        )?;
        b.position_at_end(copy);
        self.call(
            b,
            self.memcpy,
            &[data.into(), item.into(), length.into()],
            "copy_name",
        )?;
        self.return_buffer_handle(b, function, data, length)?;

        // getcwd：缓冲从 4096 字节起倍增，ERANGE 扩容，其余 errno 按宿主原因表分类。
        b.position_at_end(directory);
        b.build_unconditional_branch(attempt)?;
        b.position_at_end(attempt);
        let capacity = b.build_phi(size, "capacity")?;
        capacity.add_incoming(&[(
            &size.const_int(INITIAL_DIRECTORY_CAPACITY, false),
            directory,
        )]);
        let capacity_value = capacity.as_basic_value().into_int_value();
        let buffer = self
            .call(b, self.malloc, &[capacity_value.into()], "directory_buffer")?
            .into_pointer_value();
        b.build_conditional_branch(
            b.build_is_null(buffer, "buffer_failed")?,
            out_of_memory,
            allocated,
        )?;
        b.position_at_end(allocated);
        let answer = self
            .call(b, getcwd, &[buffer.into(), capacity_value.into()], "getcwd")?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(answer, "getcwd_failed")?, failed, found)?;
        b.position_at_end(found);
        let length = self
            .call(b, strlen, &[buffer.into()], "directory_length")?
            .into_int_value();
        let over = b.build_int_compare(
            IntPredicate::UGT,
            length,
            size.const_int(MAX_RESULT_BYTES, false),
            "directory_too_long",
        )?;
        let release_long = block("release_long");
        b.build_conditional_branch(over, release_long, found_fits)?;
        b.position_at_end(release_long);
        self.call_void(b, self.free, &[buffer.into()])?;
        b.build_unconditional_branch(too_long)?;
        b.position_at_end(found_fits);
        self.return_buffer_handle(b, function, buffer, length)?;
        b.position_at_end(failed);
        let errno = self.errno_value(b)?;
        self.call_void(b, self.free, &[buffer.into()])?;
        let range = b.build_int_compare(
            IntPredicate::EQ,
            errno,
            self.constant(libc::ERANGE),
            "erange",
        )?;
        b.build_conditional_branch(range, grow, classify)?;
        b.position_at_end(grow);
        // 下一次容量超过 Int 上限加一个终止符时，路径已不可能装进 Koven String。
        let next = b.build_int_mul(capacity_value, size.const_int(2, false), "next_capacity")?;
        let beyond = b.build_int_compare(
            IntPredicate::UGT,
            capacity_value,
            size.const_int(MAX_RESULT_BYTES, false),
            "capacity_beyond",
        )?;
        let retry = block("retry");
        b.build_conditional_branch(beyond, too_long, retry)?;
        b.position_at_end(retry);
        capacity.add_incoming(&[(&next, retry)]);
        b.build_unconditional_branch(attempt)?;
        b.position_at_end(classify);
        let status = self.classify(b, errno)?;
        self.return_status(b, status)?;

        b.position_at_end(absent);
        self.return_status(b, self.constant(ABSENT))?;
        b.position_at_end(too_long);
        self.return_status(b, self.constant(HOST_LIMIT))?;
        b.position_at_end(out_of_memory);
        self.return_status(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }
}
