//! Linux 受控故障测试共用的 LD_PRELOAD 垫片：测试时用 `cc` 把给定 C 源码编译进临时目录，以垫片运行
//! Koven 可执行文件并读回垫片日志（`SHIM_LOG` 指向的文件，每次被包装的调用一行）。
//!
//! 使用方：`net_stream_faults`（NET1 `send`／`recv`，SPEC-0971）、`net_udp_faults`（NET2
//! `sendto`／`recvmsg`，SPEC-0992）与 `net_udp_connected_faults`（NET3 区间重载与已连接 UDP 的
//! `send`／`recv`／`sendto`／`recvmsg`，SPEC-1031）。垫片源码各自定义注入规则；这里只负责编译、运行、超时与清理。
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

static NEXT_SHIM: AtomicU64 = AtomicU64::new(0);

/// 编译好的垫片；所在目录路径不含空格或冒号（LD_PRELOAD 以二者分隔条目）。
pub(super) struct Shim {
    directory: PathBuf,
    library: PathBuf,
}

impl Shim {
    /// `cc` 不可用时返回 None（调用方跳过）；可用但编译失败则断言失败。`label` 只用于临时目录名。
    pub(super) fn compile(label: &str, source_text: &str) -> Option<Self> {
        if Command::new("cc").arg("--version").output().is_err() {
            eprintln!("skipping: `cc` is unavailable, cannot build the LD_PRELOAD shim");
            return None;
        }
        let directory = std::env::temp_dir().join(format!(
            "koven-{label}-shim-{}-{}",
            std::process::id(),
            NEXT_SHIM.fetch_add(1, Ordering::Relaxed)
        ));
        let text = directory.to_str().expect("temp path must be UTF-8");
        assert!(!text.contains([' ', ':']), "LD_PRELOAD cannot name {text}");
        fs::create_dir(&directory).expect("shim directory must be creatable");
        let source = directory.join("shim.c");
        fs::write(&source, source_text).unwrap();
        let library = directory.join("shim.so");
        let compiled = Command::new("cc")
            .args(["-shared", "-fPIC", "-O2", "-Wall", "-Wextra", "-o"])
            .arg(&library)
            .arg(&source)
            .arg("-ldl")
            .output()
            .expect("cc must start");
        assert!(compiled.status.success(), "{compiled:?}");
        Some(Self { directory, library })
    }

    /// 以垫片运行程序，返回输出与垫片日志行；超时即杀掉子进程并失败（防止空转或阻塞挂住测试）。
    pub(super) fn run(
        &self,
        executable: &Path,
        settings: &[(&str, &str)],
    ) -> (Output, Vec<String>) {
        let log = self.directory.join(format!(
            "calls-{}.log",
            NEXT_SHIM.fetch_add(1, Ordering::Relaxed)
        ));
        let mut command = Command::new(executable);
        command
            .env("LD_PRELOAD", &self.library)
            .env("SHIM_LOG", &log)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in settings {
            command.env(name, value);
        }
        let mut child = command.spawn().expect("program must start");
        let timeout = Duration::from_secs(60);
        let start = Instant::now();
        while child.try_wait().expect("child status").is_none() {
            if start.elapsed() >= timeout {
                child.kill().expect("stop only this timed out child");
                let output = child.wait_with_output().expect("reap timed out child");
                panic!("{} exceeded {timeout:?}: {output:?}", executable.display());
            }
            thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().expect("reap program");
        let calls = fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        (output, calls)
    }
}

impl Drop for Shim {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.directory).expect("owned shim directory must be removable");
    }
}
