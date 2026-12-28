//! Static source nomination only. Raw traversal and cleanup still need the separate
//! exact diagnostic; accepting this candidate is never publication or routing.
use super::*;
use crate::name_resolution::SymbolKind;

fn original_source() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/native_cli/runtime_constructor.rs"
    ))
    .split_once("const PREBOUND_MAP_CHOICE: &str = r#\"")
    .unwrap()
    .1
    .split_once("\"#;")
    .unwrap()
    .0
}

#[test]
fn original_prebound_map_source_nominates_only_exact_typed_shape() {
    let original = original_source();
    // The source matcher must not whitelist spellings, IDs or literal key values.
    let renamed = original
        .replace("onLeft", "leftHandler")
        .replace("onRight", "rightHandler")
        .replace("selected", "chosen")
        .replace("withValue(0, chosen)", "withValue(11, chosen)")
        .replace("withValue(1, chosen)", "withValue(12, chosen)")
        .replace("withValue(2, chosen)", "withValue(13, chosen)");
    let reversed = original.replace(
        "if (flag) onLeft else onRight",
        "if (flag) onRight else onLeft",
    );
    assert_ne!(renamed, original);
    assert_ne!(reversed, original);
    let positives = [
        (original, false),
        (renamed.as_str(), false),
        (reversed.as_str(), true),
    ];
    let negatives = [
        original.replace("else onRight", "else onLeft"),
        original.replace("if (hit)", "if (!hit)"),
        original.replace(
            "withValue(0, selected)",
            "withValue(if (flag) 0 else 1, selected)",
        ),
        original.replace(
            "println(left); println(item)",
            "println(left); println(item); println(\"extra\")",
        ),
        original.replace(
            "    val missed =",
            "    selected(\"extra\")\n    val missed =",
        ),
        original.replace(
            "    println(left)\n    println(right)",
            "    println(right)\n    println(left)",
        ),
    ];
    assert!(negatives.iter().all(|source| source != original));
    for rooted in [false, true] {
        for (source, reversed) in positives {
            let fixture = Fixture::standard_source("cb-retained-map-source.ko", source, rooted);
            let parts = fixture.prepublication_parts();
            with_fixture_checker(&fixture, &parts, false, |checker| {
                let unit = fixture.source(0);
                let [visit] = fixture
                    .names
                    .names()
                    .index()
                    .declarations()
                    .iter()
                    .filter(|d| {
                        d.name() == "visit"
                            && d.kind() == SymbolKind::Function
                            && d.source_unit() == unit
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual visit callable")
                };
                let candidate = checker
                    .retained_map_source_candidate(visit.id())
                    .expect("exact typed source nomination only");
                assert_eq!(candidate.caller, visit.id());
                assert_eq!(candidate.scope.source_unit(), unit);
                let signature = checker
                    .typed
                    .signatures()
                    .declaration(visit.id())
                    .unwrap()
                    .callable()
                    .unwrap();
                let [table, left, right, flag] = signature.parameters() else {
                    panic!("four actual formals")
                };
                assert_eq!(candidate.receiver, table.symbol().unwrap());
                assert_eq!(candidate.selector.1, flag.symbol().unwrap());
                let root_order = if reversed {
                    [right.symbol().unwrap(), left.symbol().unwrap()]
                } else {
                    [left.symbol().unwrap(), right.symbol().unwrap()]
                };
                let ast = checker.parsed.ast().expressions();
                let slice = |id: crate::type_checking::UnitExpressionId| {
                    assert_eq!(id.source_unit(), unit);
                    fixture
                        .sources
                        .slice(ast.get(id.expression()).unwrap().span())
                        .unwrap()
                };
                assert_eq!(slice(candidate.selector.0), "flag");
                let selected_name = if source == renamed.as_str() {
                    "chosen"
                } else {
                    "selected"
                };
                assert_eq!(candidate.split.0.source_unit(), unit);
                assert_eq!(candidate.split.2, fixture.local(0, selected_name));
                assert!(slice(candidate.split.1).starts_with("if (flag)"));
                for (holder, root) in candidate.holders.iter().zip(root_order) {
                    assert_eq!(holder.declaration.source_unit(), unit);
                    assert_eq!(holder.symbol.source_unit(), unit);
                    assert_eq!(holder.capture.source, root);
                    assert!(slice(holder.capture.formation).starts_with("{ item ->"));
                }
                for (i, site) in candidate.sites.iter().enumerate() {
                    let real = checker.typed.map_with_value(site.call).unwrap();
                    assert_eq!(
                        (site.receiver, site.key, site.action),
                        (real.receiver(), real.key(), real.action())
                    );
                    assert_eq!(slice(site.receiver), "table");
                    assert_eq!(slice(site.action), selected_name);
                    assert_eq!(site.declaration.source_unit(), unit);
                    assert_eq!(site.result, fixture.local(0, ["hit", "missed", "last"][i]));
                    assert_eq!(site.guard.0.source_unit(), unit);
                    assert_eq!(slice(site.guard.1), ["hit", "!missed", "last"][i]);
                    assert_eq!(site.guard.2, i == 1);
                    assert_eq!(
                        slice(site.print),
                        ["println(\"hit\")", "println(\"miss\")", "println(\"last\")"][i]
                    );
                }
                let holder_reads = candidate.arm_reads.map(slice);
                let expected_holder_names = if reversed {
                    ["onRight", "onLeft"]
                } else if source == renamed.as_str() {
                    ["leftHandler", "rightHandler"]
                } else {
                    ["onLeft", "onRight"]
                };
                assert_eq!(holder_reads, expected_holder_names);
                assert_eq!(
                    candidate.roots.each_ref().map(|tail| tail.root),
                    [left.symbol().unwrap(), right.symbol().unwrap()]
                );
                for (i, tail) in candidate.roots.iter().enumerate() {
                    assert_eq!(tail.statement.source_unit(), unit);
                    assert_eq!(tail.read, candidate.root_reads[i]);
                    assert_eq!(slice(tail.call), ["println(left)", "println(right)"][i]);
                }
                assert_eq!(candidate.root_reads.map(slice), ["left", "right"]);
                // No checker.run(), no raw planner pass, no synthesized drops or loans.
            });
        }
        for source in &negatives {
            let fixture =
                Fixture::standard_source("cb-retained-map-source-negative.ko", source, rooted);
            let parts = fixture.prepublication_parts();
            with_fixture_checker(&fixture, &parts, false, |checker| {
                let unit = fixture.source(0);
                let [visit] = fixture
                    .names
                    .names()
                    .index()
                    .declarations()
                    .iter()
                    .filter(|d| {
                        d.name() == "visit"
                            && d.kind() == SymbolKind::Function
                            && d.source_unit() == unit
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual negative visit callable")
                };
                assert!(
                    checker.retained_map_source_candidate(visit.id()).is_none(),
                    "out-of-contract static neighbour: {source}"
                );
            });
        }
    }
}
