//! Real executable CLI host includes std Range, Result, Text and Display.
use super::*;

const ORIGINAL: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) {
            var f: () -> Unit = {}
            for (flag in flags) { f = if (flag) ({ read(xs) }) else ({ read(ys) }) }
            val used = f()
        }";

const ENTRY: &str = r#"
fun main(): Unit {
    run(listOf(7), listOf(9), listOf<Boolean>())
    run(listOf(7), listOf(9), listOf(true, true, false))
    run(listOf(7), listOf(9), listOf(false, false, false, false, false, false, false, true))
    println("done")
}
"#;

#[test]
fn project_finite_owned_loop_checks_real_standard_sources_and_runs_last_selected() {
    assert_eq!(ORIGINAL.len(), 253);
    let project = TestProject::create("finite-owned-host");
    let manifest = project.manifest(&["koven-std"]);
    // Real occupied standard root/path, intentionally NOT an authorized
    // standard source. The production host must add a distinct real asset.
    let path = "koven-std/koven/algorithms/ranges.ko";
    let entry = "koven.algorithms.main";
    let observed = ORIGINAL.replace("fun read(xs: List<Int>) {}",
        r#"fun read(xs: List<Int>) { if (xs[0] == 7) { println("seven") } else { println("nine") } }"#);
    for (idx, (source, expected)) in [
        (ORIGINAL, b"done\n".as_slice()),
        (observed.as_str(), b"nine\nseven\ndone\n".as_slice()),
    ]
    .into_iter()
    .enumerate()
    {
        project.write(path, &format!("package koven.algorithms\n{source}{ENTRY}"));
        let output = project.join(&format!("finite-owned-exe-{idx}"));
        let built = project_build(&manifest, entry, &output, None);
        assert!(
            built.status.success() && built.stderr.is_empty(),
            "{built:?}"
        );
        let ran = Command::new(&output).output().unwrap();
        assert!(ran.status.success() && ran.stderr.is_empty(), "{ran:?}");
        assert_eq!(ran.stdout, expected);
    }

    // A second user's ownership error vetoes publication; the finite site's
    // own diagnostic must still appear, not vanish after it was held.
    let bad = "koven-std/zzz/Moves.ko";
    project.write(bad, "package zzz\nfun take(own xs: List<Int>) {}\nfun bad(own xs: List<Int>) { take(xs)\ntake(xs) }");
    let forbidden = project.join("forbidden-exe");
    let built = project_build(&manifest, entry, &forbidden, Some("json"));
    assert!(!built.status.success() && !forbidden.exists(), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(
        stderr.contains("L0131") && stderr.contains("L0164"),
        "{stderr}"
    );
    fs::remove_file(project.join(bad)).unwrap();

    // Identical lexical shapes in different user sources do not race for a
    // global lane. Both remain independently diagnosed and no code is staged.
    project.write(
        "koven-std/zzz/Other.ko",
        &format!("package zzz\n{ORIGINAL}"),
    );
    let built = project_build(&manifest, entry, &forbidden, Some("json"));
    assert!(!built.status.success() && !forbidden.exists(), "{built:?}");
    let stderr = String::from_utf8_lossy(&built.stderr);
    assert!(stderr.matches(r#""L0164""#).count() >= 2, "{stderr}");
    assert_no_build_temporaries(project.path());
}
