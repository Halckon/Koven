//! A negative source-graph observation, not a lowered or runtime case.
use super::register_standard;
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_unit_names},
    diagnostic::Severity,
    name_resolution::SymbolKind,
    parser::Expression,
    source::SourceMap,
    type_checking::{
        BuiltinType, UnitCallTarget, UnitExpressionId, UnitTypeKind, check_compilation_unit_types,
        standard_environments,
    },
};

const ORIGINAL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../conformance/probes/z20_neg_discard_result.ko"
));

#[test]
fn original_z20_discards_canonical_result_reports_l0171_in_both_graphs() {
    // Match the existing canonical census layouts exactly. The second layout
    // is a Project-like source graph, not a host CLI or native invocation.
    let project = format!("package app\n{ORIGINAL}");
    for (layout, root, path, text) in [
        (
            "single-like graph",
            "single",
            "z20_neg_discard_result.ko",
            ORIGINAL,
        ),
        (
            "Project-like source/graph",
            "src",
            "app/main.ko",
            project.as_str(),
        ),
    ] {
        let mut sources = SourceMap::new();
        let user = sources.add_source(path, text).unwrap();
        let mut descriptors = vec![UnitSourceDescriptor::new(root, path, user)];
        let (mut names, mut types) = standard_environments();
        register_standard(&mut sources, &mut descriptors, &mut names, &mut types);
        let [result_source] = descriptors
            .iter()
            .filter(|d| {
                d.root_identity() == Some("koven-std")
                    && d.logical_path() == Some("koven/core/result.ko")
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual standard Result asset");
        };
        let result_source = result_source.source_id();
        let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
        let sources = snapshot.sources();
        assert_eq!(sources.source_text(user), Ok(text));
        assert!(
            snapshot.names().diagnostics().is_empty(),
            "raw L0080 is not the intended negative: {:?}",
            snapshot.names().diagnostics()
        );
        let names = snapshot
            .validated_names()
            .expect("canonical names must succeed");
        let index = names.names().index();
        let result_declaration = names
            .builtin_result_declaration()
            .expect("authorized builtin Result");
        let result = &index.declarations()[result_declaration.index()];
        assert_eq!(result.id(), result_declaration);
        assert_eq!(result.name(), "Result");
        assert_eq!(result.name_span().source_id(), result_source);
        assert_ne!(result_source, user);
        let [producer] = index
            .declarations()
            .iter()
            .filter(|d| {
                d.name() == "makeResult"
                    && d.kind() == SymbolKind::Function
                    && d.name_span().source_id() == user
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authored producer declaration");
        };
        let inputs = snapshot.inputs();
        let [input] = inputs
            .iter()
            .filter(|input| input.source_id() == user)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual user source");
        };
        let ast = input.parsed().ast();
        let [(id, span)] = ast
            .expressions()
            .iter()
            .filter_map(|(id, row)| {
                (matches!(row.payload(), Expression::Call { .. })
                    && sources.slice(row.span()) == Ok("makeResult()"))
                .then_some((id, row.span()))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual discarded call");
        };
        assert_eq!(span.source_id(), user);
        assert_eq!(span.start(), text.find("    makeResult()").unwrap() + 4);
        assert_eq!(span.end(), span.start() + "makeResult()".len());
        let call = UnitExpressionId::new(producer.source_unit(), id);
        let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
        let [diagnostic] = raw.diagnostics() else {
            panic!(
                "exactly one actual type diagnostic, not a name failure: {:?}",
                raw.diagnostics()
            );
        };
        assert_eq!(diagnostic.code().to_string(), "L0171");
        assert_eq!(diagnostic.severity(), Severity::Error);
        assert_eq!(diagnostic.primary_span(), span);
        let actual = raw
            .call(call)
            .expect("resolved original call before discard rejection");
        assert_eq!(actual.target(), UnitCallTarget::Declaration(producer.id()));
        let signature = raw
            .signatures()
            .declaration(producer.id())
            .unwrap()
            .callable()
            .unwrap();
        assert_eq!(actual.return_type(), signature.return_type());
        let int = raw.types().builtin(BuiltinType::Int).unwrap();
        let string = raw.types().builtin(BuiltinType::String).unwrap();
        assert!(matches!(raw.types().get(actual.return_type()),
            Some(UnitTypeKind::Nominal { declaration, arguments })
                if *declaration == result_declaration && arguments.as_slice() == [int, string]));
        println!(
            "canonical-z20 {layout} actual types:L0171 user={user:?} span={span:?} call={call:?} canonical_result={result_declaration:?} source={result_source:?}; lowering not entered"
        );
    }
}
