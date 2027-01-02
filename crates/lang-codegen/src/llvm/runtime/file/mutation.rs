//! SPEC-1598：按路径删除、改名与同一打开句柄 sync 的宿主 helper（Guide 13 文件删除与改名）。
//!
//! - `i32 koven.file.remove(ptr path, i64 path_length)`：`unlink` 一次，EINTR 重试；末段是链接时
//!   删链接本身。目录一律拒绝，返回 [`IS_DIRECTORY`]：Linux 报 EISDIR；macOS 报 EPERM，此时以
//!   `fstatat(…, AT_SYMLINK_NOFOLLOW)` 复核，是目录才报 [`IS_DIRECTORY`]，否则仍按 EPERM 分类。
//!   复核只影响失败分类，不在删除前检查。
//! - `i32 koven.file.rename(ptr from, i64 from_length, ptr to, i64 to_length, i32 replace)`：
//!   `replace` 非零时 `rename`（原子替换）；为 0 时 Linux 经 `syscall(SYS_renameat2, …,
//!   RENAME_NOREPLACE)`、macOS 经 `renamex_np(…, RENAME_EXCL)`，目标已存在报 EEXIST（-19）。
//!   不预先 stat，不回退为非原子实现；宿主或文件系统不支持不替换改名时返回 [`NO_REPLACE_UNSUPPORTED`]
//!   （ENOSYS、ENOTSUP、EOPNOTSUPP）或 [`NO_REPLACE_INVALID`]（EINVAL：不支持或非法移动，宿主不区分）。
//!   目录照宿主语义放行；目标是非空目录（ENOTEMPTY，或替换模式下的 EEXIST）返回
//!   [`DIRECTORY_NOT_EMPTY`]。EINTR 重试。
//! - `i32 koven.file.handle_sync(i64 fd)`：对已打开描述符 `fsync`，EINTR 重试；不关闭描述符。
//!
//! 三者成功返回 0，失败返回负分类码；路径复制分配失败返回 [`ALLOCATION_FAILED`]。

use super::directory::STAT_SIZE;
use super::*;

/// 删除目标是目录（与读流打开目录同码）；Koven 侧归为 Other（"path is a directory"）。
const IS_DIRECTORY: i32 = -11;
/// 宿主或文件系统不支持不替换改名。
const NO_REPLACE_UNSUPPORTED: i32 = -21;
/// 不替换改名遇到 EINVAL：文件系统不支持该标志，或是把目录移进自身等非法移动。
const NO_REPLACE_INVALID: i32 = -22;
/// 改名目标是非空目录。
const DIRECTORY_NOT_EMPTY: i32 = -23;

#[cfg(target_os = "linux")]
const RENAME_NOREPLACE: u64 = libc::RENAME_NOREPLACE as u64;
/// `<stdio.h>` 的 `RENAME_EXCL`（Darwin）。
#[cfg(target_os = "macos")]
const RENAME_EXCL: u64 = 0x0000_0004;

impl<'ctx> Natives<'ctx> {
    /// 反复调用 `call` 直到结果非负或失败原因不是 EINTR。返回后 builder 停在成功块；
    /// 返回失败块与其中可用的 errno。
    fn retrying(
        &self,
        b: &Builder<'ctx>,
        function: FunctionValue<'ctx>,
        label: &str,
        call: &dyn Fn(&Builder<'ctx>) -> Result<IntValue<'ctx>, LlvmAdapterError>,
    ) -> Result<(BasicBlock<'ctx>, IntValue<'ctx>), LlvmAdapterError> {
        let block = |name: &str| {
            self.context
                .append_basic_block(function, &format!("{label}_{name}"))
        };
        let attempt = block("attempt");
        let errno_block = block("errno");
        let failed = block("failed");
        let done = block("done");
        b.build_unconditional_branch(attempt)?;
        b.position_at_end(attempt);
        let result = call(b)?;
        let negative = b.build_int_compare(
            IntPredicate::SLT,
            result,
            result.get_type().const_zero(),
            "negative",
        )?;
        b.build_conditional_branch(negative, errno_block, done)?;
        b.position_at_end(errno_block);
        let errno = self.errno_value(b)?;
        let interrupted =
            b.build_int_compare(IntPredicate::EQ, errno, self.constant(libc::EINTR), "eintr")?;
        b.build_conditional_branch(interrupted, attempt, failed)?;
        b.position_at_end(done);
        Ok((failed, errno))
    }

    fn errno_is(
        &self,
        b: &Builder<'ctx>,
        errno: IntValue<'ctx>,
        codes: &[i32],
        name: &str,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let mut any = self.context.bool_type().const_zero();
        for code in codes {
            let hit = b.build_int_compare(IntPredicate::EQ, errno, self.constant(*code), name)?;
            any = b.build_or(any, hit, name)?;
        }
        Ok(any)
    }

    pub(super) fn define_remove(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, pointer) = (self.int, self.long, self.size, self.pointer);
        let unlink = declare(llvm, "unlink", int.fn_type(&[pointer.into()], false))?;
        let fstatat = self.declare_fstatat(llvm)?;
        let function = self.function(
            llvm,
            "koven.file.remove",
            int.fn_type(&[pointer.into(), size.into()], false),
        );
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let length = function.get_nth_param(1).expect("length").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let out_of_memory = block("out_of_memory");
        b.position_at_end(entry);
        let stat_buffer =
            b.build_alloca(long.array_type(STAT_SIZE.div_ceil(8) as u32), "stat_buffer")?;
        let c_path = self.c_path(b, function, path, length, out_of_memory)?;
        let (failed, errno) = self.retrying(b, function, "unlink", &|b| {
            Ok(self
                .call(b, unlink, &[c_path.into()], "unlinked")?
                .into_int_value())
        })?;
        self.call_void(b, self.free, &[c_path.into()])?;
        b.build_return(Some(&self.constant(0)))?;

        let directory = block("is_directory");
        let check_permission = block("check_permission");
        let probe = block("probe");
        let probed = block("probed");
        let classified = block("classified");
        b.position_at_end(failed);
        let is_directory = self.errno_is(b, errno, &[libc::EISDIR], "eisdir")?;
        b.build_conditional_branch(is_directory, directory, check_permission)?;
        b.position_at_end(check_permission);
        let denied = self.errno_is(b, errno, &[libc::EPERM], "eperm")?;
        b.build_conditional_branch(denied, probe, classified)?;
        // 复核只为区分 macOS 的“目录”与真正的权限拒绝；失败按原 errno 分类。
        b.position_at_end(probe);
        let stat_status = self
            .call(
                b,
                fstatat,
                &[
                    self.constant(libc::AT_FDCWD).into(),
                    c_path.into(),
                    stat_buffer.into(),
                    self.constant(libc::AT_SYMLINK_NOFOLLOW).into(),
                ],
                "stat_status",
            )?
            .into_int_value();
        let stat_ok =
            b.build_int_compare(IntPredicate::EQ, stat_status, self.constant(0), "stat_ok")?;
        b.build_conditional_branch(stat_ok, probed, classified)?;
        b.position_at_end(probed);
        let format = self.stat_format(b, stat_buffer)?;
        let is_directory = b.build_int_compare(
            IntPredicate::EQ,
            format,
            format.get_type().const_int(libc::S_IFDIR as u64, false),
            "probed_directory",
        )?;
        b.build_conditional_branch(is_directory, directory, classified)?;

        b.position_at_end(directory);
        self.call_void(b, self.free, &[c_path.into()])?;
        b.build_return(Some(&self.constant(IS_DIRECTORY)))?;
        b.position_at_end(classified);
        let status = self.classify(b, errno)?;
        self.call_void(b, self.free, &[c_path.into()])?;
        b.build_return(Some(&status))?;
        b.position_at_end(out_of_memory);
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;
        Ok(function)
    }

    /// 宿主的不替换改名；Linux 经 `syscall`，避免依赖较新 C 库的 `renameat2` 符号。
    #[cfg(target_os = "linux")]
    fn declare_rename_no_replace(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        declare(
            llvm,
            "syscall",
            self.long.fn_type(&[self.long.into()], true),
        )
    }

    #[cfg(target_os = "macos")]
    fn declare_rename_no_replace(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, pointer) = (self.int, self.pointer);
        declare(
            llvm,
            "renamex_np",
            int.fn_type(&[pointer.into(), pointer.into(), int.into()], false),
        )
    }

    /// 变参 `syscall` 的整数实参一律按 64 位符号扩展传入。
    #[cfg(target_os = "linux")]
    fn call_rename_no_replace(
        &self,
        b: &Builder<'ctx>,
        callee: FunctionValue<'ctx>,
        from: PointerValue<'ctx>,
        to: PointerValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        let long = self.long;
        let at_cwd = long.const_int(libc::AT_FDCWD as i64 as u64, true);
        Ok(self
            .call(
                b,
                callee,
                &[
                    long.const_int(libc::SYS_renameat2 as u64, false).into(),
                    at_cwd.into(),
                    from.into(),
                    at_cwd.into(),
                    to.into(),
                    long.const_int(RENAME_NOREPLACE, false).into(),
                ],
                "renamed_exclusive",
            )?
            .into_int_value())
    }

    #[cfg(target_os = "macos")]
    fn call_rename_no_replace(
        &self,
        b: &Builder<'ctx>,
        callee: FunctionValue<'ctx>,
        from: PointerValue<'ctx>,
        to: PointerValue<'ctx>,
    ) -> Result<IntValue<'ctx>, LlvmAdapterError> {
        Ok(self
            .call(
                b,
                callee,
                &[
                    from.into(),
                    to.into(),
                    self.int.const_int(RENAME_EXCL, false).into(),
                ],
                "renamed_exclusive",
            )?
            .into_int_value())
    }

    pub(super) fn define_rename(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, size, pointer) = (self.int, self.size, self.pointer);
        let rename = declare(
            llvm,
            "rename",
            int.fn_type(&[pointer.into(), pointer.into()], false),
        )?;
        let exclusive = self.declare_rename_no_replace(llvm)?;
        let function = self.function(
            llvm,
            "koven.file.rename",
            int.fn_type(
                &[
                    pointer.into(),
                    size.into(),
                    pointer.into(),
                    size.into(),
                    int.into(),
                ],
                false,
            ),
        );
        let param = |index: u32| function.get_nth_param(index).expect("rename parameter");
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let out_of_memory = block("out_of_memory");
        let source_out_of_memory = block("source_out_of_memory");
        let replacing = block("replacing");
        let keeping = block("keeping");
        b.position_at_end(entry);
        let from = self.c_path(
            b,
            function,
            param(0).into_pointer_value(),
            param(1).into_int_value(),
            out_of_memory,
        )?;
        let to = self.c_path(
            b,
            function,
            param(2).into_pointer_value(),
            param(3).into_int_value(),
            source_out_of_memory,
        )?;
        let replace = b.build_int_compare(
            IntPredicate::NE,
            param(4).into_int_value(),
            int.const_zero(),
            "replace",
        )?;
        b.build_conditional_branch(replace, replacing, keeping)?;
        let release = |b: &Builder<'ctx>| -> Result<(), LlvmAdapterError> {
            self.call_void(b, self.free, &[from.into()])?;
            self.call_void(b, self.free, &[to.into()])
        };
        for (start, replaces) in [(replacing, true), (keeping, false)] {
            b.position_at_end(start);
            let label = if replaces {
                "rename"
            } else {
                "rename_exclusive"
            };
            let (failed, errno) = self.retrying(b, function, label, &|b| {
                if replaces {
                    Ok(self
                        .call(b, rename, &[from.into(), to.into()], "renamed")?
                        .into_int_value())
                } else {
                    self.call_rename_no_replace(b, exclusive, from, to)
                }
            })?;
            release(b)?;
            b.build_return(Some(&self.constant(0)))?;
            b.position_at_end(failed);
            let mut status = self.classify(b, errno)?;
            // 替换模式下 POSIX 允许非空目录目标报 EEXIST；不替换模式下 EEXIST 就是目标已存在。
            let not_empty = if replaces {
                &[libc::ENOTEMPTY, libc::EEXIST][..]
            } else {
                &[libc::ENOTEMPTY][..]
            };
            let mut cases = vec![(not_empty, DIRECTORY_NOT_EMPTY, "not_empty")];
            if !replaces {
                cases.push((
                    &[libc::EINVAL][..],
                    NO_REPLACE_INVALID,
                    "no_replace_invalid",
                ));
                cases.push((
                    &[libc::ENOSYS, libc::ENOTSUP, libc::EOPNOTSUPP][..],
                    NO_REPLACE_UNSUPPORTED,
                    "no_replace_unsupported",
                ));
            }
            for (codes, code, name) in cases {
                let hit = self.errno_is(b, errno, codes, name)?;
                status = b
                    .build_select(hit, self.constant(code), status, name)?
                    .into_int_value();
            }
            release(b)?;
            b.build_return(Some(&status))?;
        }
        b.position_at_end(source_out_of_memory);
        self.call_void(b, self.free, &[from.into()])?;
        b.build_unconditional_branch(out_of_memory)?;
        b.position_at_end(out_of_memory);
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;
        Ok(function)
    }

    pub(super) fn define_handle_sync(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long) = (self.int, self.long);
        let fsync = declare(llvm, "fsync", int.fn_type(&[int.into()], false))?;
        let function = self.function(
            llvm,
            "koven.file.handle_sync",
            int.fn_type(&[long.into()], false),
        );
        let descriptor = function.get_nth_param(0).expect("fd").into_int_value();
        let b = &self.context.create_builder();
        b.position_at_end(self.context.append_basic_block(function, "entry"));
        let descriptor = b.build_int_truncate(descriptor, int, "fd")?;
        let (failed, errno) = self.retrying(b, function, "fsync", &|b| {
            Ok(self
                .call(b, fsync, &[descriptor.into()], "synced")?
                .into_int_value())
        })?;
        b.build_return(Some(&self.constant(0)))?;
        b.position_at_end(failed);
        let status = self.classify(b, errno)?;
        b.build_return(Some(&status))?;
        Ok(function)
    }
}
