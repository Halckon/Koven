//! NET0：从测试进程观察每一步的真实描述符，避免把端口重绑当作同号 fd 复用。
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use super::super::macos_leaks;
use super::TestDirectory;

const CYCLE: &str = r#"
fun loopback(): SocketAddr = SocketAddr(IpAddr.V4(127u, 0u, 0u, 1u), 0u)

fun replacement(): Result<TcpListener, NetError> {
    val old = TcpListener.bind(loopback())?
    step("old")
    old.close()?
    step("closed")
    val fresh = TcpListener.bind(loopback())?
    step("reused")
    return Ok(fresh)
}

fun duplicate(addr: SocketAddr): Result<Unit, NetError> {
    val again = TcpListener.bind(addr)?
    return again.close()
}

fun inUse(error: NetError): Boolean = error.kind == NetErrorKind.AddressInUse

fun done(): Unit {}

fun cycle(): Result<Unit, NetError> {
    val keeper = TcpListener.bind(loopback())?
    step("keeper")
    val fresh = replacement()?
    val address = fresh.localAddr()?
    step("returned")
    val conflict = duplicate(address)
    if (conflict is Err && inUse(conflict.error)) { step("in-use") }
    keeper.close()?
    if (fresh.localAddr()? == address) { step("alone") }
    return Ok(done())
}

fun main(): Unit {
    step("base")
    val result = cycle()
    if (result is Ok) { step("dropped") }
}
"#;

const STEPS: &str = "base\nkeeper\nold\nclosed\nreused\nreturned\nin-use\nalone\ndropped\n";

#[cfg(target_os = "macos")]
#[test]
fn listener_release_and_reuse_report_zero_leaks_on_both_entries() {
    let failures = macos_leaks::check_programs(
        "import koven.net.*\nfun step(stage: String): Unit = println(stage)\n",
        &[("listener_cycle", CYCLE, STEPS.as_bytes())],
        &[],
    );
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[cfg(target_os = "macos")]
fn descriptors(pid: u32) -> BTreeSet<i32> {
    let mut slots = [libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    }; 64];
    let capacity = std::mem::size_of_val(&slots) as i32;
    // SAFETY: 存活的直接子进程停在 stdin，slots 在本次调用期间独占且有 capacity 字节。
    let bytes = unsafe {
        libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDLISTFDS,
            0,
            slots.as_mut_ptr().cast(),
            capacity,
        )
    };
    assert!(bytes > 0 && bytes < capacity, "incomplete fd list: {bytes}");
    assert_eq!(bytes as usize % std::mem::size_of::<libc::proc_fdinfo>(), 0);
    slots[..bytes as usize / std::mem::size_of::<libc::proc_fdinfo>()]
        .iter()
        .map(|slot| slot.proc_fd)
        .collect()
}

#[cfg(target_os = "linux")]
fn descriptors(pid: u32) -> BTreeSet<i32> {
    fs::read_dir(format!("/proc/{pid}/fd"))
        .unwrap()
        .map(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_str()
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect()
}

fn added_fd(before: &BTreeSet<i32>, after: &BTreeSet<i32>) -> i32 {
    assert!(before.is_subset(after), "{before:?} -> {after:?}");
    assert_eq!(after.len(), before.len() + 1, "{before:?} -> {after:?}");
    *after.difference(before).next().unwrap()
}

#[test]
fn close_then_reuse_the_same_fd_and_drop_back_to_baseline_on_both_entries() {
    let source = format!(
        "import koven.net.*\nimport koven.io.stdin\n\
         fun step(stage: String): Unit {{ println(stage); val gate = stdin.readLine(1) }}\n{CYCLE}"
    );
    let directory = TestDirectory::create();
    for entry in ["single", "project"] {
        let executable = macos_leaks::build_entry(&directory, entry, &source);
        let path = directory.join("steps");
        let mut child = Command::new(executable)
            .stdin(Stdio::piped())
            .stdout(fs::File::create(&path).unwrap())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        let mut snapshots = Vec::new();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(30) {
                child.kill().unwrap();
                let output = child.wait_with_output().unwrap();
                panic!("{entry} stalled after {snapshots:?}: {output:?}");
            }
            // 看到完整标记再拍快照；发出单个换行才允许子进程进入下一步。
            let text = fs::read_to_string(&path).unwrap();
            if text.ends_with('\n') && text.lines().count() > snapshots.len() {
                snapshots.push(descriptors(child.id()));
                child.stdin.as_mut().unwrap().write_all(b"\n").unwrap();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{entry}: {output:?}"
        );
        assert_eq!(fs::read_to_string(path).unwrap(), STEPS, "{entry}");
        let [
            base,
            keeper,
            old,
            closed,
            reused,
            returned,
            busy,
            alone,
            dropped,
        ]: [_; 9] = snapshots.try_into().expect("one snapshot per step");
        added_fd(&base, &keeper);
        let old_fd = added_fd(&keeper, &old);
        assert_eq!(closed, keeper, "{entry}: explicit close");
        assert_eq!(reused, old, "{entry}: descriptor reuse");
        assert_eq!(returned, reused, "{entry}: old owner's scope ended");
        assert_eq!(busy, returned, "{entry}: failed bind");
        assert_eq!(added_fd(&base, &alone), old_fd, "{entry}: fresh still live");
        assert_eq!(dropped, base, "{entry}: scope drop");
    }
}
