//! STD-ID：`FileId`、`File.fileId`、`File.linkFileId`、`FileSource.fileId`、`FileSink.fileId`。
use std::{
    fs,
    os::unix::fs::symlink,
    path::Path,
    process::{Command, Output, Stdio},
};

use super::{TestDirectory, net_timeout::build_both_entries};

const PRELUDE: &str = r#"
import koven.io.File
import koven.io.FileId
import koven.io.FileSink
import koven.io.FileSource
import koven.io.IoError
import koven.io.IoErrorKind

fun kindName(kind: IoErrorKind): String = when (kind) {
    IoErrorKind.InvalidInput -> "InvalidInput"
    IoErrorKind.NotFound -> "NotFound"
    IoErrorKind.PermissionDenied -> "PermissionDenied"
    IoErrorKind.InvalidEncoding -> "InvalidEncoding"
    IoErrorKind.LimitExceeded -> "LimitExceeded"
    IoErrorKind.Interrupted -> "Interrupted"
    IoErrorKind.Other -> "Other"
}

fun describe(err: IoError): String = err.operation + " " + kindName(err.kind)
"#;

fn program(root: &Path, body: &str) -> String {
    let root = root.to_str().expect("UTF-8 test directory");
    format!("{PRELUDE}\nconst val ROOT: String = \"{root}\"\n{body}")
}

fn for_both_entries(body: &str, prepare: impl Fn(&Path), expected_stdout: &str) {
    let directory = TestDirectory::create();
    let data = directory.join("data");
    let entries = build_both_entries(&directory, &program(&data, body));
    for (label, executable) in entries {
        if data.exists() {
            fs::remove_dir_all(&data).unwrap();
        }
        fs::create_dir(&data).unwrap();
        prepare(&data);
        let output: Output = Command::new(&executable)
            .stdin(Stdio::null())
            .output()
            .expect("program must start");
        assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected_stdout,
            "{label}"
        );
        assert!(output.stderr.is_empty(), "{label}: {output:?}");
    }
}

#[test]
fn file_id_matches_across_links_and_open_handles_in_both_entries() {
    for_both_entries(
        r#"
fun exercise(): Result<Unit, IoError> {
    val file = ROOT + "/a.txt"
    val other = ROOT + "/b.txt"
    val hard = ROOT + "/a.hard"
    val link = ROOT + "/a.link"

    val idFile = File.fileId(file)?
    val idOther = File.fileId(other)?
    val idHard = File.fileId(hard)?
    val idLinkFollow = File.fileId(link)?
    val idLinkSelf = File.linkFileId(link)?

    val src = File.source(file)?
    val idSrc = src.fileId()?
    src.close()?

    val sink = File.sink(file, true)?
    val idSink = sink.fileId()?
    sink.close()?

    println("sameHard=${idFile == idHard}")
    println("sameLinkFollow=${idFile == idLinkFollow}")
    println("diffLinkSelf=${idFile != idLinkSelf}")
    println("diffOther=${idFile != idOther}")
    println("sameSrc=${idFile == idSrc}")
    println("sameSink=${idFile == idSink}")
    println("matchesIsSame=${File.isSameFile(file, hard)?}")
    return Ok(Unit)
}

fun main() {
    val r = exercise()
    if (r is Err) { println(describe(r.error)) }
    val missing = File.fileId(ROOT + "/missing")
    if (missing is Err) { println(describe(missing.error)) }
    val nul = File.linkFileId(ROOT + "/a\0b")
    if (nul is Err) { println(describe(nul.error)) }
}
"#,
        |data| {
            fs::write(data.join("a.txt"), "alpha").unwrap();
            fs::write(data.join("b.txt"), "beta").unwrap();
            fs::hard_link(data.join("a.txt"), data.join("a.hard")).unwrap();
            symlink("a.txt", data.join("a.link")).unwrap();
        },
        "sameHard=true\nsameLinkFollow=true\ndiffLinkSelf=true\ndiffOther=true\n\
         sameSrc=true\nsameSink=true\nmatchesIsSame=true\n\
         File.fileId NotFound\nFile.linkFileId InvalidInput\n",
    );
}
