//! Source-identified route evidence beside the CLI subprocess behavior tests.
use super::{SymbolKind, lower_owned_unit_with_entry, observe};
use lang_frontend::{
    analysis::{
        UnitSourceDescriptor, analyze_final_basic_unit_ownership, analyze_unit_names,
        append_builtin_display,
    },
    ownership_checking::owned_compilation_unit_view,
    parser::{Item, NameMarker},
    source::SourceMap,
    type_checking::{
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};
#[path = "../../../../tests/fixtures/v1_refine_sources.rs"]
mod v1_refine_sources;

#[test]
fn query_pipeline_v1_default_routes_callback_bodies_through_refine() {
    verify_routes(
        &v1_refine_sources::query_source(),
        &["forEachInt", "countBy"],
    );
}

#[test]
fn linked_stack_v1_default_routes_owned_node_transitions_through_refine() {
    verify_routes(&v1_refine_sources::stack_source(), &["pop", "reverse"]);
}

#[test]
fn tail_result_if_closes_through_ordinary_refine() {
    verify_routes(
        include_str!("../../../../tests/fixtures/tail_result_if_close.ko"),
        &["work"],
    );
}

fn verify_routes(text: &str, required: &[&str]) {
    // Same source bytes as the CLI tests, represented by two rooted Unit
    // layouts. The CLI tests separately exercise actual file/project loading.
    for root in ["single", "src"] {
        verify_rooted_layout(root, text, required);
    }
}

fn verify_rooted_layout(root: &str, text: &str, required: &[&str]) {
    const PATH: &str = "main.ko";
    const STD: &str = "koven-std";
    let mut sources = SourceMap::new();
    let source = sources.add_source(PATH, text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, PATH, source)];
    let (mut names, mut types) = standard_environments();

    macro_rules! standard {
        ($path:literal) => {{
            let id = sources
                .add_source(
                    concat!("koven-std/", $path),
                    include_str!(concat!("../../../../../lang-std/", $path)),
                )
                .unwrap();
            descriptors.push(UnitSourceDescriptor::new(STD, $path, id));
            id
        }};
    }
    let range = standard!("koven/algorithms/ranges.ko");
    types.authorize_range_source(&sources, range).unwrap();
    types
        .authorize_range_extension_source(&sources, range)
        .unwrap();
    let result = standard!("koven/core/result.ko");
    names.authorize_builtin_source(&sources, result).unwrap();
    let text_source = standard!("koven/text/text.ko");
    types.authorize_text_source(&sources, text_source).unwrap();
    append_builtin_display(&mut sources, &mut descriptors, &mut names, STD).unwrap();

    let unit = analyze_unit_names(sources, descriptors, names).unwrap();
    let names = unit.validated_names().expect("valid source names");
    assert!(unit.names().diagnostics().is_empty());
    let sources = unit.sources();
    let inputs = unit.inputs();
    let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    let final_types = complete_compilation_unit_types(sources, &inputs, names, &types, &typed)
        .expect("strict type admission")
        .to_owned_receipt();
    let (checked, special) =
        analyze_final_basic_unit_ownership(sources, &inputs, names, &types, typed, &final_types)
            .unwrap();
    assert!(
        special.is_none(),
        "these fixtures use the ordinary Unit route"
    );
    let (typed, owned) = checked.into_result().expect("basic ownership admission");
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    let owned = owned.validate().expect("validated ordinary ownership");
    let view = owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned)
        .unwrap()
        .with_final_types(&final_types)
        .unwrap();
    let entry = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|d| {
            d.kind() == SymbolKind::Function
                && d.name_span().source_id() == source
                && d.name() == "main"
        })
        .expect("source entry")
        .id();
    let (lowered, routes) = observe(|| lower_owned_unit_with_entry(&view, entry));
    let (program, _) = lowered.expect("ordinary Unit lowers");
    crate::ssa::verify::verify_program(&program).expect("ordinary SSA verifies");
    let parsed = unit
        .parsed_files()
        .iter()
        .find(|parsed| parsed.source_id() == source)
        .expect("same parsed source used by Unit");

    for name in required {
        let source_functions = parsed
            .ast()
            .items()
            .iter()
            .filter_map(|(_, node)| match node.payload() {
                Item::Function {
                    name: NameMarker::Present(span),
                    ..
                } if sources.slice(*span) == Ok(*name) => Some(node.span()),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [span] = source_functions.as_slice() else {
            panic!("{root}: expected unique fixture declaration {name}");
        };
        let mut instances = 0;
        for function in program
            .modules
            .iter()
            .flat_map(|module| &module.functions)
            .filter(|function| function.origin.span() == *span)
        {
            instances += 1;
            let key = (function.name.clone(), span.start(), span.end());
            assert!(
                ["refine", "owned-nested"].iter().any(|route| routes
                    .get(route)
                    .is_some_and(|entries| entries.contains(&key))),
                "{root}: {name} instance {key:?} must complete Refine, routes {routes:?}"
            );
        }
        assert!(instances > 0, "{root}: no emitted instance of {name}");
    }
}
