//! Production LSP UnitSession adds the canonical Display source itself.
use super::*;

#[test]
fn real_display_bootstrap_accepts_finite_owned_capture_without_ignoring_other_sources() {
    let source = "package app
fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) {
    var f: () -> Unit = {}
    for (flag in flags) { f = if (flag) ({ read(xs) }) else ({ read(ys) }) }
    val used = f()
}";
    let good = UnitSession::new(config(source, false)).unwrap();
    let diagnostics = publications(good.publications().unwrap());
    assert!(
        diagnostics.iter().all(|file| file.diagnostics.is_empty()),
        "{diagnostics:?}"
    );
    let duplicate = source.replacen("package app", "package lib", 1);
    let both = UnitSession::new(config_with_provider(&duplicate, source, true)).unwrap();
    let diagnostics = publications(both.publications().unwrap());
    let rejected = diagnostics
        .iter()
        .flat_map(|file| &file.diagnostics)
        .filter(|diagnostic| diagnostic.code == Some(NumberOrString::String("L0164".to_string())))
        .count();
    assert_eq!(rejected, 2, "{diagnostics:?}");
}
