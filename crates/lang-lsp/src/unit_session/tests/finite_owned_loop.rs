//! Production LSP UnitSession adds the canonical Display source itself.
use lang_frontend::{
    ownership_checking::UnitLoweringFacts,
    source::SourceId,
    type_checking::{UnitItemId, UnitStatementId},
};

use super::*;
use crate::unit_analysis_snapshot::UnitAnalysisSnapshot;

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
    let session_snapshot = &good.snapshot.analysis;
    let configured_consumer = good
        .config
        .sources()
        .iter()
        .position(|source| source.uri().as_str() == CONSUMER_URI)
        .expect("configured consumer URI");
    let source_id = good.snapshot.source_ids[configured_consumer];
    let (run, provider) = qualified_loop(session_snapshot, source_id);
    let owned = session_snapshot
        .owned()
        .expect("configured ownership product");
    assert!(
        owned.clone().validate().is_ok(),
        "configured ownership must validate"
    );
    let selected = owned
        .selected_owned_function(run)
        .expect("selected run receipt");
    assert_eq!(selected.provider(), provider);
    assert_eq!(owned.selected_owned_loop(provider), Some(selected));

    let standalone =
        format!("{source}\nfun main(): Unit {{ run(listOf(7), listOf(9), listOf(true)) }}");
    let (standalone_id, recovered) = crate::analysis::analyze("file:///finite.ko", &standalone)
        .expect("standalone recovery with embedded Display");
    assert!(
        recovered
            .diagnostics()
            .iter()
            .all(|d| d.code().to_string() != "L0164"),
        "{:?}",
        recovered.diagnostics()
    );
    let (recovered_run, recovered_provider) = qualified_loop(&recovered, standalone_id);
    for (reference, declaration, name) in [
        ("read(xs)", "fun read", "read"),
        ("read(ys)", "fun read", "read"),
        ("run(listOf", "fun run", "run"),
    ] {
        let at = standalone.find(reference).unwrap();
        let expected = standalone.find(declaration).unwrap() + "fun ".len();
        let [target] = recovered
            .definitions()
            .targets_at(recovered_run.source_unit(), at)
        else {
            panic!("expected one qualified definition for {reference}");
        };
        assert_eq!(target.source_unit, recovered_run.source_unit());
        assert_eq!(target.span.source_id(), standalone_id);
        assert_eq!(
            (target.span.start(), target.span.end()),
            (expected, expected + name.len())
        );
    }
    let recovery_ownership = recovered.owned().expect("standalone raw ownership product");
    let recovery_receipt = recovery_ownership.selected_owned_function(recovered_run);
    if let Some(receipt) = recovery_receipt {
        assert_eq!(receipt.provider(), recovered_provider);
        assert_eq!(
            recovery_ownership.selected_owned_loop(recovered_provider),
            Some(receipt)
        );
    }
    eprintln!(
        "standalone Display recovery: raw ownership present, selected receipt {}, validate {}",
        recovery_receipt.is_some(),
        recovery_ownership.clone().validate().is_ok()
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

fn qualified_loop(
    snapshot: &UnitAnalysisSnapshot,
    source: SourceId,
) -> (UnitItemId, UnitStatementId) {
    let names = snapshot.name_snapshot();
    let unit = names
        .names()
        .index()
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == source)
        .expect("actual source in Unit")
        .id();
    let parsed = names
        .parsed_files()
        .iter()
        .find(|parsed| parsed.source_id() == source)
        .expect("actual parsed source");
    let run = UnitItemId::new(unit, parsed.roots()[1]);
    let local_loops = snapshot
        .typed()
        .expect("actual analyzed types")
        .sequential_iterations()
        .iter()
        .filter(|loop_| loop_.statement().source_unit() == unit)
        .collect::<Vec<_>>();
    let [provider] = local_loops.as_slice() else {
        panic!("expected exactly one actual user-source provider: {local_loops:?}");
    };
    (run, provider.statement())
}
