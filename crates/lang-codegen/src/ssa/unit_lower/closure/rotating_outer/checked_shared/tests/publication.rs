//! Same checked Unit keeps ordinary facts from both its own and other sources.
use super::*;
use lang_frontend::{
    analysis::analyze_basic_unit_ownership,
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        UnitDropTarget, UnitLoweringFacts, UnitPreflightFacts, owned_compilation_unit_view,
    },
    parser::parse_file,
    source::SourceMap,
    type_checking::{
        UnitItemId, check_compilation_unit_types, complete_compilation_unit_types,
        standard_environments,
    },
};

const OWN_SOURCE_EXTRA: &str = "
fun sameFile(input: List<Int>): Unit {
    val local = listOf(7)
    for (_ in input) {}
}
";
const OTHER_HEALTHY: &str = "package z
fun disjoint(input: List<Int>): Unit {
    val unrelated = listOf(8)
    for (_ in input) {}
}
";
const OTHER_BAD: &str = "package z
fun identity(own item: String): String = item
fun disjoint(item: String): Unit { val rejected = identity(item) }
";

const MIXED: &str = r#"package app
import koven.algorithms.take
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun paired(a: List<Int>, b: View<Int>, own flag: Int): Unit {
    if (flag == 1) {
        if (a.size == 2) { println("whole-two") }
        for (item in b) { if (item == 7) { println("prefix-seven") } }
    }
}
fun consume(own xs: List<Int>): Unit { if (xs.size == 2) { println("moved") } }
fun runMixed(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    val n: Int = 1
    paired(id(xs), take(id(xs), n), if (stop) { return } else 1)
    consume(xs)
}
fun mixedEntry(): Unit {
    runMixed(true); println("early returned")
    runMixed(false); println("normal returned")
}"#;

// All branches use the ordinary source, type, and ownership entry. There is
// no alternate fact provider or feature-enabled lowering in this fixture.
pub(super) fn check_publication() {
    let same = format!("{SOURCE}{OWN_SOURCE_EXTRA}");
    for healthy in [true, false] {
        let mut sources = SourceMap::new();
        let units = [
            ("rotation.ko", same.as_str()),
            (
                "z/disjoint.ko",
                if healthy { OTHER_HEALTHY } else { OTHER_BAD },
            ),
        ];
        let ids = units.map(|(path, source)| sources.add_source(path, source).unwrap());
        let parsed =
            ids.map(|source| parse_file(&sources, &lex(&sources, source).unwrap()).unwrap());
        assert!(parsed.iter().all(|file| file.diagnostics().is_empty()));
        let mut inputs = vec![
            SourceUnitInput::new("root", units[0].0, ids[0], &parsed[0]),
            SourceUnitInput::new("root", units[1].0, ids[1], &parsed[1]),
        ];
        let mut mixed_files = Vec::new();
        let (env, mut types) = standard_environments();
        if healthy {
            for (package, path, text) in [
                (
                    "std",
                    "koven/algorithms/ranges.ko",
                    include_str!(concat!(
                        env!("CARGO_MANIFEST_DIR"),
                        "/../lang-std/koven/algorithms/ranges.ko"
                    )),
                ),
                ("app", "app/mixed.ko", MIXED),
            ] {
                let id = sources.add_source(path, text).unwrap();
                let file = parse_file(&sources, &lex(&sources, id).unwrap()).unwrap();
                assert!(file.diagnostics().is_empty());
                if package == "std" {
                    types.authorize_range_source(&sources, id).unwrap();
                    types
                        .authorize_range_extension_source(&sources, id)
                        .unwrap();
                }
                mixed_files.push((package, path, id, file));
            }
            inputs.extend(
                mixed_files.iter().map(|(package, path, id, file)| {
                    SourceUnitInput::new(package, path, *id, file)
                }),
            );
        }
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
            .unwrap()
            .validate()
            .unwrap();
        let raw_types = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        assert!(
            complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw_types).is_ok()
        );
        let Ok((typed, raw)) =
            analyze_basic_unit_ownership(&sources, &inputs, &names, &types, raw_types)
                .unwrap()
                .into_result()
        else {
            panic!("same strict source facts must reach ordinary ownership");
        };
        let declaration = |name| {
            names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|row| row.name() == name)
                .unwrap()
        };
        let run = declaration("run");
        let item = UnitItemId::new(run.source_unit(), run.root());
        if !healthy {
            let diagnostics = raw.diagnostics();
            assert_eq!(
                diagnostics.len(),
                2,
                "ordinary failure must restore exact rotation obstruction"
            );
            assert!(
                diagnostics
                    .iter()
                    .any(|row| row.primary_span().source_id() == ids[0]
                        && row.code().to_string() == "L0164"
                        && sources.slice(row.primary_span()).ok() == Some("xs"))
            );
            assert!(
                diagnostics
                    .iter()
                    .any(|row| row.primary_span().source_id() == ids[1]
                        && row.code().to_string() == "L0133")
            );
            assert!(!raw.requires_shared_rotation(item));
            assert!(raw.shared_rotation(typed.types(), run.id(), item).is_none());
            assert!(
                raw.drops().is_empty() && raw.iterations().is_empty() && raw.loans().is_empty()
            );
            assert!(raw.validate().is_err());
            continue;
        }
        assert!(raw.diagnostics().is_empty());
        assert!(raw.requires_shared_rotation(item));
        assert!(raw.shared_rotation(typed.types(), run.id(), item).is_some());
        for (name, physical) in [("sameFile", ids[0]), ("disjoint", ids[1])] {
            let neighbour = declaration(name);
            let item = UnitItemId::new(neighbour.source_unit(), neighbour.root());
            assert!(!raw.requires_shared_rotation(item));
            let file = parsed
                .iter()
                .find(|file| file.source_id() == physical)
                .unwrap();
            let own_span = file.ast().items().get(neighbour.root()).unwrap().span();
            let in_scope = |s: lang_frontend::source::Span| {
                s.source_id() == physical
                    && own_span.start() <= s.start()
                    && s.end() <= own_span.end()
            };
            assert!(
                raw.drops()
                    .iter()
                    .any(|row| matches!(row.target(), UnitDropTarget::Named(_))
                        && in_scope(row.value_origin()))
            );
            assert_eq!(
                raw.iterations()
                    .iter()
                    .filter(|plan| {
                        let statement = plan.descriptor().statement();
                        statement.source_unit() == neighbour.source_unit()
                            && file
                                .ast()
                                .statements()
                                .get(statement.statement())
                                .is_ok_and(|node| in_scope(node.span()))
                    })
                    .count(),
                1
            );
        }
        let mixed = declaration("runMixed");
        let mixed_item = UnitItemId::new(mixed.source_unit(), mixed.root());
        assert!(!raw.requires_shared_rotation(mixed_item));
        let pair = raw
            .same_backing_range(mixed_item)
            .expect("E2 receipt in the same Unit");
        assert!(pair.mixed_chains().is_some());
        assert!(pair.chains().is_none());
        assert!(raw.same_backing_range(item).is_none());
        let checked = raw.validate().unwrap();
        let view = owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &checked)
            .unwrap();
        // Exercise the named owner and both disjoint ordinary bodies with the
        // exact same validated Unit product; each must retain its own gate.
        for name in ["run", "sameFile", "disjoint", "mixedEntry"] {
            let (program, _) =
                crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, declaration(name).id())
                    .unwrap();
            crate::ssa::verify::verify_program(&program).unwrap();
        }
    }
}
