//! SPEC-1432: bounded writes and explicit synchronization on existing paths.
use super::*;

const OUTSIDE_FILE: i32 = -10;

#[derive(Clone, Copy)]
pub(super) enum Action<'ctx> {
    WriteAt(FunctionValue<'ctx>),
    FileSync,
    DirectorySync,
}

impl<'ctx> Natives<'ctx> {
    pub(super) fn define_existing(
        &self,
        llvm: &LlvmModule<'ctx>,
        action: Action<'ctx>,
    ) -> Result<FunctionValue<'ctx>, LlvmAdapterError> {
        let (int, long, size, ptr) = (self.int, self.long, self.size, self.pointer);
        let path_only = int.fn_type(&[ptr.into(), size.into()], false);
        let (name, ty) = match action {
            Action::FileSync => ("koven.file.sync", path_only),
            Action::DirectorySync => ("koven.directory.sync", path_only),
            Action::WriteAt(_) => (
                "koven.file.write_at",
                int.fn_type(
                    &[
                        ptr.into(),
                        size.into(),
                        ptr.into(),
                        size.into(),
                        long.into(),
                    ],
                    false,
                ),
            ),
        };
        let function = self.function(llvm, name, ty);
        let block = |name: &str| self.context.append_basic_block(function, name);
        let b = &self.context.create_builder();
        let entry = block("entry");
        let oom = block("out_of_memory");
        b.position_at_end(oom);
        b.build_return(Some(&self.constant(ALLOCATION_FAILED)))?;
        b.position_at_end(entry);
        let status = b.build_alloca(int, "status")?;
        let buf = b.build_alloca(
            long.array_type(directory::STAT_SIZE.div_ceil(8) as u32),
            "stat_buffer",
        )?;
        let path = function
            .get_nth_param(0)
            .expect("path")
            .into_pointer_value();
        let len = function
            .get_nth_param(1)
            .expect("path length")
            .into_int_value();
        let c_path = self.c_path(b, function, path, len, oom)?;
        // O_NONBLOCK avoids hanging on a FIFO before we can inspect the open file.
        let directory = matches!(action, Action::DirectorySync);
        let flags = if directory {
            libc::O_RDONLY
        } else {
            libc::O_WRONLY
        };
        let fd = self.open_path(
            b,
            function,
            c_path,
            flags | libc::O_NOFOLLOW | libc::O_NONBLOCK,
            &|b, error| {
                b.build_return(Some(&error))?;
                Ok(())
            },
        )?;
        let done = block("close");
        let checked_call = |callee,
                            args: &[BasicMetadataValueEnum<'ctx>],
                            label: &str|
         -> Result<(), LlvmAdapterError> {
            let retry = block(label);
            let check = block("check_errno");
            let ok = block("success");
            b.build_unconditional_branch(retry)?;
            b.position_at_end(retry);
            let result = self.call(b, callee, args, label)?.into_int_value();
            let negative = b.build_int_compare(
                IntPredicate::SLT,
                result,
                result.get_type().const_zero(),
                "negative",
            )?;
            b.build_conditional_branch(negative, check, ok)?;
            b.position_at_end(check);
            let errno = self.errno_value(b)?;
            let interrupted = b.build_int_compare(
                IntPredicate::EQ,
                errno,
                self.constant(libc::EINTR),
                "interrupted",
            )?;
            b.build_store(status, self.classify(b, errno)?)?;
            b.build_conditional_branch(interrupted, retry, done)?;
            b.position_at_end(ok);
            Ok(())
        };
        let stat = declare(llvm, "fstat", int.fn_type(&[int.into(), ptr.into()], false))?;
        checked_call(stat, &[fd.into(), buf.into()], "stat")?;
        let format = self.stat_format(b, buf)?;
        let expected = if directory {
            libc::S_IFDIR
        } else {
            libc::S_IFREG
        };
        let matches = b.build_int_compare(
            IntPredicate::EQ,
            format,
            format.get_type().const_int(expected as u64, false),
            "expected_kind",
        )?;
        let valid = block("valid");
        b.build_store(status, self.constant(OTHER))?;
        b.build_conditional_branch(matches, valid, done)?;
        b.position_at_end(valid);
        let outcome = if let Action::WriteAt(writer) = action {
            let bytes = function
                .get_nth_param(2)
                .expect("bytes")
                .into_pointer_value();
            let length = function
                .get_nth_param(3)
                .expect("byte count")
                .into_int_value();
            let offset = function.get_nth_param(4).expect("offset").into_int_value();
            let end = self.stat_file_size(b, buf)?;
            let sized = block("sized");
            let negative =
                b.build_int_compare(IntPredicate::SLT, end, long.const_zero(), "negative_size")?;
            b.build_conditional_branch(negative, done, sized)?;
            b.position_at_end(sized);
            // Check by subtraction, never offset + length. The private descriptor
            // means that seek and write-all share an offset with no other caller.
            let in_file = b.build_int_compare(IntPredicate::ULE, offset, end, "in_file")?;
            let remaining = b.build_int_sub(end, offset, "remaining")?;
            let fits = b.build_int_compare(IntPredicate::ULE, length, remaining, "fits")?;
            let seek = block("seek");
            b.build_store(status, self.constant(OUTSIDE_FILE))?;
            b.build_conditional_branch(b.build_and(in_file, fits, "bounded")?, seek, done)?;
            b.position_at_end(seek);
            let lseek = declare(
                llvm,
                "lseek",
                long.fn_type(&[int.into(), long.into(), int.into()], false),
            )?;
            checked_call(
                lseek,
                &[
                    fd.into(),
                    offset.into(),
                    self.constant(libc::SEEK_SET).into(),
                ],
                "lseek",
            )?;
            self.write_all_status(b, writer, fd, bytes, length)?
        } else {
            let sync = declare(llvm, "fsync", int.fn_type(&[int.into()], false))?;
            checked_call(sync, &[fd.into()], "fsync")?;
            self.constant(0)
        };
        b.build_store(status, outcome)?;
        b.build_unconditional_branch(done)?;
        b.position_at_end(done);
        let code = b.build_load(int, status, "result")?.into_int_value();
        self.close_with_status(b, function, fd, code)?;
        Ok(function)
    }
}
