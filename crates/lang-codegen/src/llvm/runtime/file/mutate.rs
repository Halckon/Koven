//! STD-B1：`File.remove`、`File.rename`、`File.create` 的宿主实现。
use super::stdout_write::declare;
use super::*;

#[cfg(target_os = "macos")]
const AT_FDCWD: i32 = -2;
#[cfg(target_os = "macos")]
const RENAME_EXCL: u32 = 4;

#[cfg(target_os = "linux")]
const AT_FDCWD: i32 = -100;
#[cfg(target_os = "linux")]
const RENAME_NOREPLACE: u32 = 1;

impl<'ctx> Natives<'ctx> {
    /// `i32 koven.file.remove(ptr path, i64 length)`：调用 `unlink`。
    pub(super) fn define_remove(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, size, pointer) = (self.int, self.size, self.pointer);
        let unlink = declare(llvm, "unlink", int.fn_type(&[pointer.into()], false))?;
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
        let failed = block("remove_failed");
        let ok = block("remove_ok");
        let out_of_memory = block("out_of_memory");
        b.position_at_end(entry);
        let c_path = self.c_path(b, function, path, length, out_of_memory)?;
        let status = self
            .call(b, unlink, &[c_path.into()], "unlink_status")?
            .into_int_value();
        let is_ok = b.build_int_compare(IntPredicate::EQ, status, self.constant(0), "is_ok")?;
        b.build_conditional_branch(is_ok, ok, failed)?;

        b.position_at_end(ok);
        self.call_void(b, self.free, &[c_path.into()])?;
        b.build_return(Some(&self.constant(0)))?;

        b.position_at_end(failed);
        let errno = self.errno_value(b)?;
        let code = self.classify(b, errno)?;
        self.call_void(b, self.free, &[c_path.into()])?;
        b.build_return(Some(&code))?;

        b.position_at_end(out_of_memory);
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;
        Ok(function)
    }

    /// `i32 koven.file.rename(ptr from, i64 from_len, ptr to, i64 to_len, i32 replace)`：
    /// `replace != 0` 使用 `rename`；`replace == 0` 使用原子不覆盖重命名。
    pub(super) fn define_rename(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, size, pointer) = (self.int, self.size, self.pointer);
        let rename_fn = declare(
            llvm,
            "rename",
            int.fn_type(&[pointer.into(), pointer.into()], false),
        )?;
        #[cfg(target_os = "macos")]
        let rename_excl = declare(
            llvm,
            "renameatx_np",
            int.fn_type(
                &[
                    int.into(),
                    pointer.into(),
                    int.into(),
                    pointer.into(),
                    int.into(),
                ],
                false,
            ),
        )?;
        #[cfg(target_os = "linux")]
        let syscall_fn = declare(
            llvm,
            "syscall",
            self.long.fn_type(&[self.long.into()], true),
        )?;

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
        let from = function
            .get_nth_param(0)
            .expect("from")
            .into_pointer_value();
        let from_len = function
            .get_nth_param(1)
            .expect("from_len")
            .into_int_value();
        let to = function.get_nth_param(2).expect("to").into_pointer_value();
        let to_len = function.get_nth_param(3).expect("to_len").into_int_value();
        let replace = function.get_nth_param(4).expect("replace").into_int_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let oom_from = block("oom_from");
        let oom_to = block("oom_to");
        let do_replace = block("do_replace");
        let do_excl = block("do_excl");
        let check = block("check");
        let ok = block("rename_ok");
        let failed = block("rename_failed");

        b.position_at_end(entry);
        let c_from = self.c_path(b, function, from, from_len, oom_from)?;
        let c_to = self.c_path(b, function, to, to_len, oom_to)?;
        let want_replace =
            b.build_int_compare(IntPredicate::NE, replace, self.constant(0), "want_replace")?;
        b.build_conditional_branch(want_replace, do_replace, do_excl)?;

        b.position_at_end(do_replace);
        let status_replace = self
            .call(
                b,
                rename_fn,
                &[c_from.into(), c_to.into()],
                "status_replace",
            )?
            .into_int_value();
        b.build_unconditional_branch(check)?;

        b.position_at_end(do_excl);
        #[cfg(target_os = "macos")]
        let status_excl = self
            .call(
                b,
                rename_excl,
                &[
                    self.constant(AT_FDCWD).into(),
                    c_from.into(),
                    self.constant(AT_FDCWD).into(),
                    c_to.into(),
                    self.int.const_int(RENAME_EXCL as u64, false).into(),
                ],
                "status_excl",
            )?
            .into_int_value();
        #[cfg(target_os = "linux")]
        let status_excl = {
            let raw = self
                .call(
                    b,
                    syscall_fn,
                    &[
                        self.long.const_int(libc::SYS_renameat2 as u64, true).into(),
                        self.constant(AT_FDCWD).into(),
                        c_from.into(),
                        self.constant(AT_FDCWD).into(),
                        c_to.into(),
                        self.int.const_int(RENAME_NOREPLACE as u64, false).into(),
                    ],
                    "status_excl_raw",
                )?
                .into_int_value();
            b.build_int_truncate(raw, int, "status_excl")?
        };
        b.build_unconditional_branch(check)?;

        b.position_at_end(check);
        let status = b.build_phi(int, "status")?;
        status.add_incoming(&[(&status_replace, do_replace), (&status_excl, do_excl)]);
        let is_ok = b.build_int_compare(
            IntPredicate::EQ,
            status.as_basic_value().into_int_value(),
            self.constant(0),
            "is_ok",
        )?;
        b.build_conditional_branch(is_ok, ok, failed)?;

        b.position_at_end(ok);
        self.call_void(b, self.free, &[c_from.into()])?;
        self.call_void(b, self.free, &[c_to.into()])?;
        b.build_return(Some(&self.constant(0)))?;

        b.position_at_end(failed);
        let errno = self.errno_value(b)?;
        let code = self.classify(b, errno)?;
        self.call_void(b, self.free, &[c_from.into()])?;
        self.call_void(b, self.free, &[c_to.into()])?;
        b.build_return(Some(&code))?;

        b.position_at_end(oom_to);
        self.call_void(b, self.free, &[c_from.into()])?;
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;

        b.position_at_end(oom_from);
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;
        Ok(function)
    }

    /// `i64 koven.file.create(ptr path, i64 length)`：以 `O_WRONLY | O_CREAT | O_EXCL` 独占新建文件。
    pub(super) fn define_create(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (long, size, pointer) = (self.long, self.size, self.pointer);
        let function = self.function(
            llvm,
            "koven.file.create",
            long.fn_type(&[pointer.into(), size.into()], false),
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
        let ret = |b: &Builder<'ctx>, status: IntValue<'ctx>| -> Result<(), LlvmAdapterError> {
            let wide = b.build_int_s_extend(status, long, "status")?;
            b.build_return(Some(&wide))?;
            Ok(())
        };
        let c_path = self.c_path(b, function, path, length, out_of_memory)?;
        let descriptor = self.open_path(
            b,
            function,
            c_path,
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            &ret,
        )?;
        let wide = b.build_int_z_extend(descriptor, long, "descriptor_long")?;
        b.build_return(Some(&wide))?;

        b.position_at_end(out_of_memory);
        ret(b, self.constant(ALLOCATION_FAILED))?;
        Ok(function)
    }

    /// `i32 koven.file.create_symbolic_link(ptr target, i64 target_len, ptr link, i64 link_len)`：
    /// 调用 POSIX `symlink(target, link)`，返回 0 或负分类码。
    pub(super) fn define_create_symbolic_link(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, size, pointer) = (self.int, self.size, self.pointer);
        let symlink_fn = declare(
            llvm,
            "symlink",
            int.fn_type(&[pointer.into(), pointer.into()], false),
        )?;
        let function = self.function(
            llvm,
            "koven.file.create_symbolic_link",
            int.fn_type(
                &[pointer.into(), size.into(), pointer.into(), size.into()],
                false,
            ),
        );
        let target = function
            .get_nth_param(0)
            .expect("target")
            .into_pointer_value();
        let target_len = function
            .get_nth_param(1)
            .expect("target_len")
            .into_int_value();
        let link = function
            .get_nth_param(2)
            .expect("link")
            .into_pointer_value();
        let link_len = function
            .get_nth_param(3)
            .expect("link_len")
            .into_int_value();

        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let oom_target = block("oom_target");
        let oom_link = block("oom_link");
        let ok = block("symlink_ok");
        let failed = block("symlink_failed");

        b.position_at_end(entry);
        let c_target = self.c_path(b, function, target, target_len, oom_target)?;
        let c_link = self.c_path(b, function, link, link_len, oom_link)?;
        let status = self
            .call(
                b,
                symlink_fn,
                &[c_target.into(), c_link.into()],
                "symlink_status",
            )?
            .into_int_value();
        let is_ok = b.build_int_compare(IntPredicate::EQ, status, self.constant(0), "is_ok")?;
        b.build_conditional_branch(is_ok, ok, failed)?;

        b.position_at_end(ok);
        self.call_void(b, self.free, &[c_target.into()])?;
        self.call_void(b, self.free, &[c_link.into()])?;
        b.build_return(Some(&self.constant(0)))?;

        b.position_at_end(failed);
        let errno = self.errno_value(b)?;
        let code = self.classify(b, errno)?;
        self.call_void(b, self.free, &[c_target.into()])?;
        self.call_void(b, self.free, &[c_link.into()])?;
        b.build_return(Some(&code))?;

        b.position_at_end(oom_link);
        self.call_void(b, self.free, &[c_target.into()])?;
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;

        b.position_at_end(oom_target);
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;
        Ok(function)
    }
}
