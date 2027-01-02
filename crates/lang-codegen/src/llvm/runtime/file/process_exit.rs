//! SPEC-0969：`koven.system.exitProcess` 的宿主 helper（Guide 13 进程退出）。
//!
//! 直接 `_exit(status)`：不运行 Koven 析构、不 join 线程、不刷新任何库缓冲（本库输出本就
//! 无库缓冲）。父进程经普通等待接口观察到 status 的低 8 位。
//! `kovenc test` 需要在不读用户输出、不看退出码的前提下区分主动退出：监督器为每个测试设置
//! 环境变量 [`EXIT_MARKER_VARIABLE`] 为其私有临时目录中的路径，helper 退出前创建该文件。
//! 变量不存在（普通 `run` 与 build 产物）时不触碰文件系统；创建失败也照常退出。
//! 处于 `stdin.withRawMode` 作用域内时，`_exit` 前先恢复进入原始模式之前的终端设置。

use super::*;

/// 监督器传入的标记文件路径变量；与 `lang-cli` 测试监督保持同名。
pub(crate) const EXIT_MARKER_VARIABLE: &str = "KOVEN_TEST_EXIT_MARKER";

impl<'ctx> Natives<'ctx> {
    /// `i32 koven.process.exit(i32 status)`；从不返回，名义 i32 结果只为复用整数 helper 调用形态。
    pub(super) fn define_process_exit(
        &self,
        llvm: &LlvmModule<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, pointer) = (self.int, self.pointer);
        let void = self.context.void_type();
        let getenv = declare(llvm, "getenv", pointer.fn_type(&[pointer.into()], false))?;
        let exit = declare(llvm, "_exit", void.fn_type(&[int.into()], false))?;
        let function = self.function(
            llvm,
            "koven.process.exit",
            int.fn_type(&[int.into()], false),
        );
        let status = function.get_nth_param(0).expect("status").into_int_value();
        let b = &self.context.create_builder();
        let block = |name| self.context.append_basic_block(function, name);
        let entry = block("entry");
        let mark = block("mark");
        let close = block("close");
        let leave = block("exit");

        b.position_at_end(entry);
        let variable = b.build_global_string_ptr(EXIT_MARKER_VARIABLE, "exit_marker_variable")?;
        let path = self
            .call(b, getenv, &[variable.as_pointer_value().into()], "marker")?
            .into_pointer_value();
        b.build_conditional_branch(b.build_is_null(path, "unmarked")?, leave, mark)?;

        // 标记只表示“走过主动退出”；打开失败不改变退出语义。
        b.position_at_end(mark);
        let descriptor = self
            .call(
                b,
                self.open,
                &[
                    path.into(),
                    self.constant(libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC | libc::O_CLOEXEC)
                        .into(),
                    self.constant(0o600).into(),
                ],
                "marker_descriptor",
            )?
            .into_int_value();
        let failed =
            b.build_int_compare(IntPredicate::SLT, descriptor, self.constant(0), "unopened")?;
        b.build_conditional_branch(failed, leave, close)?;
        b.position_at_end(close);
        self.call(b, self.close, &[descriptor.into()], "marker_closed")?;
        b.build_unconditional_branch(leave)?;

        b.position_at_end(leave);
        // SYS-TERM：在原始模式作用域内退出时先恢复终端（见 raw_mode）。
        if let Some(restore) = llvm.get_function(super::raw_mode::RAW_EMERGENCY_RESTORE) {
            b.build_call(restore, &[], "")?;
        }
        b.build_call(exit, &[status.into()], "")?;
        b.build_unreachable()?;
        Ok(function)
    }
}
