//! End-to-end v0.8 Python `ctypes` FFI interoperability test exercising
//! `NullableStringView`, `NullableScalarSliceView`, `NullablePodStructSliceView`,
//! `inout String` + `String?` return (`0/1/2/3`), and `CFUNCTYPE` callbacks.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_DIR_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn create(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let id = NEXT_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "koven-c-lib-v08-py-{prefix}-{}-{nanos}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_kovenc(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kovenc"))
        .args(args)
        .output()
        .expect("spawn kovenc")
}

const SOURCE_KO: &str = r#"
value class Point(val x: Int, val y: Int)

fun optStrLen(s: String?): Int {
    if (s != null) {
        return s.length
    }
    return -1
}

fun optSumInts(xs: List<Int>?): Int {
    if (xs != null) {
        var acc = 0
        for (v in xs) {
            acc = acc + v
        }
        return acc
    }
    return -1
}

fun optSumPoints(pts: List<Point>?): Int {
    if (pts != null) {
        var acc = 0
        for (p in pts) {
            acc = acc + p.x + p.y
        }
        return acc
    }
    return -1
}

fun evalOptCb(s: String?, xs: List<Int>?, cb: (String?, List<Int>?) -> Int): Int {
    return cb(s, xs)
}

fun echoWithLog(label: String?, inout log: String): String? {
    if (label != null) {
        log = log + ":" + label
        return "" + label
    }
    log = log + ":null"
    return null
}
"#;

const PY_HOST: &str = r#"
import ctypes
import sys

lib_path = sys.argv[1]
lib = ctypes.CDLL(lib_path)

class Point(ctypes.Structure):
    _fields_ = [("x", ctypes.c_int32), ("y", ctypes.c_int32)]

CB_TYPE = ctypes.CFUNCTYPE(
    ctypes.c_int32,
    ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t, ctypes.c_bool,
    ctypes.POINTER(ctypes.c_int32), ctypes.c_size_t, ctypes.c_bool,
    ctypes.c_void_p,
)

lib.c_opt_str_len.argtypes = [ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t, ctypes.c_bool]
lib.c_opt_str_len.restype = ctypes.c_int32

lib.c_opt_sum_ints.argtypes = [ctypes.POINTER(ctypes.c_int32), ctypes.c_size_t, ctypes.c_bool]
lib.c_opt_sum_ints.restype = ctypes.c_int32

lib.c_opt_sum_points.argtypes = [ctypes.POINTER(Point), ctypes.c_size_t, ctypes.c_bool]
lib.c_opt_sum_points.restype = ctypes.c_int32

lib.c_eval_opt_cb.argtypes = [
    ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t, ctypes.c_bool,
    ctypes.POINTER(ctypes.c_int32), ctypes.c_size_t, ctypes.c_bool,
    CB_TYPE, ctypes.c_void_p,
]
lib.c_eval_opt_cb.restype = ctypes.c_int32

lib.c_echo_with_log.argtypes = [
    ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t, ctypes.c_bool,
    ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t),
    ctypes.POINTER(ctypes.c_uint8), ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t),
]
lib.c_echo_with_log.restype = ctypes.c_int32

# NullableStringView
assert lib.c_opt_str_len(None, 0, False) == -1
assert lib.c_opt_str_len(None, 0, True) == 0
raw = "你好".encode("utf-8")
buf = (ctypes.c_uint8 * len(raw)).from_buffer_copy(raw)
assert lib.c_opt_str_len(buf, len(raw), True) == 6

# NullableScalarSliceView
assert lib.c_opt_sum_ints(None, 0, False) == -1
assert lib.c_opt_sum_ints(None, 0, True) == 0
ints = (ctypes.c_int32 * 3)(10, -2, 7)
assert lib.c_opt_sum_ints(ints, 3, True) == 15

# NullablePodStructSliceView
assert lib.c_opt_sum_points(None, 0, False) == -1
assert lib.c_opt_sum_points(None, 0, True) == 0
pts = (Point * 2)(Point(1, 2), Point(3, 4))
assert lib.c_opt_sum_points(pts, 2, True) == 10

# Callback receiving (String?, List<Int>?)
def py_cb(sp, slen, spresent, xp, xlen, xpresent, _ud):
    a = int(slen) if spresent else -100
    b = sum(xp[i] for i in range(xlen)) if xpresent else -10
    return a + b

cb = CB_TYPE(py_cb)
assert lib.c_eval_opt_cb(None, 0, False, None, 0, False, cb, None) == -110
assert lib.c_eval_opt_cb(buf, len(raw), True, ints, 3, True, cb, None) == 21
assert lib.c_eval_opt_cb(None, 0, True, None, 0, True, cb, None) == 0

# inout String + String? param + String? return (status 0 / 2)
log_buf = (ctypes.c_uint8 * 32)()
log_buf[0] = ord("p")
log_len = ctypes.c_size_t(1)
out_buf = (ctypes.c_uint8 * 16)()
out_len = ctypes.c_size_t(0)
assert lib.c_echo_with_log(buf, len(raw), True, log_buf, 32, ctypes.byref(log_len), out_buf, 16, ctypes.byref(out_len)) == 0
assert bytes(log_buf[:log_len.value]) == "p:你好".encode("utf-8")
assert bytes(out_buf[:out_len.value]) == raw

log_buf[0] = ord("p")
log_len = ctypes.c_size_t(1)
out_len = ctypes.c_size_t(0x1234)
assert lib.c_echo_with_log(None, 0, False, log_buf, 32, ctypes.byref(log_len), None, 0, ctypes.byref(out_len)) == 2
assert bytes(log_buf[:log_len.value]) == b"p:null"
assert out_len.value == 0x1234

print("python_v08_ctypes ok")
"#;

#[test]
fn cli_v08_python_ctypes_nullable_views_and_callbacks() {
    let dir = TempDir::create("ctypes");
    let ko = dir.path().join("v08_py.ko");
    fs::write(&ko, SOURCE_KO).expect("write source");
    let dist = dir.path().join("dist");
    let dist_str = dist.to_str().unwrap();

    let out = run_kovenc(&[
        "build",
        ko.to_str().unwrap(),
        "--lib-kind",
        "shared",
        "--lib-name",
        "v08_py",
        "--out-dir",
        dist_str,
        "--export",
        "optStrLen:c_opt_str_len",
        "--export",
        "optSumInts:c_opt_sum_ints",
        "--export",
        "optSumPoints:c_opt_sum_points",
        "--export",
        "evalOptCb:c_eval_opt_cb",
        "--export",
        "echoWithLog:c_echo_with_log",
    ]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "shared build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let dylib = if cfg!(target_os = "macos") {
        dist.join("libv08_py.dylib")
    } else {
        dist.join("libv08_py.so")
    };
    let py_file = dir.path().join("host.py");
    fs::write(&py_file, PY_HOST).expect("write host.py");
    let py_run = Command::new("python3")
        .arg(&py_file)
        .arg(&dylib)
        .output()
        .expect("run python3 host");
    assert_eq!(
        py_run.status.code(),
        Some(0),
        "python3 failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&py_run.stdout),
        String::from_utf8_lossy(&py_run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&py_run.stdout).trim(),
        "python_v08_ctypes ok"
    );
}
