//! SPEC-0567: export verified IR from the original V1 conformance programs.
use super::{Context, MemoryBuffer, PathBuf, fs, mark_address_sanitizer};
use crate::{
    llvm::render_verified_program_with_entry, native_tests::TestDirectory,
    ssa::unit_lower::lower_owned_unit_with_entry,
};
use lang_frontend::{
    analysis::{
        UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names,
        append_builtin_display,
    },
    name_resolution::SymbolKind,
    ownership_checking::owned_compilation_unit_view,
    source::SourceMap,
    type_checking::{
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};
use std::path::Path;

const RESULT_PATH: &str = "koven/core/result.ko";
const RESULT: &str = include_str!("../../../lang-std/koven/core/result.ko");

macro_rules! program {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                "../../../../conformance/programs/",
                $name,
                "/main.ko"
            )),
            include_bytes!(concat!(
                "../../../../conformance/programs/",
                $name,
                "/expected.txt"
            ))
            .as_slice(),
        )
    };
}

#[test]
fn v1_programs_export_verified_sanitizer_ir() {
    let temporary = TestDirectory::create();
    let directory = std::env::var_os("KOVEN_SANITIZER_CONFORMANCE_ARTIFACTS")
        .map_or_else(|| temporary.join("conformance"), PathBuf::from);
    fs::create_dir(&directory).expect("conformance sanitizer export directory must be new");
    for (name, source, expected) in [
        program!("raii_state_machine"),
        program!("varint_codec"),
        program!("word_count"),
    ] {
        let project = format!("package app\n{source}");
        for (mode, root, path, text) in [
            ("single", "single", "main.ko", source),
            ("project", "src", "app/main.ko", project.as_str()),
        ] {
            let label = format!("{name}-{mode}");
            let case = directory.join(&label);
            fs::create_dir(&case).unwrap();
            fs::write(case.join("main.ko"), text).unwrap();
            fs::write(case.join("expected.txt"), expected).unwrap();
            export_ir(&case, &label, root, path, text);
        }
    }
}

fn export_ir(directory: &Path, label: &str, root: &str, path: &str, text: &str) {
    // Both layouts use real rooted Unit inputs. In particular varint_codec needs the
    // actual built-in Result source, which cannot be appended to a lone MemoryDocument.
    let mut sources = SourceMap::new();
    let source = sources.add_source(path, text).unwrap();
    let result = sources.add_source(RESULT_PATH, RESULT).unwrap();
    let mut descriptors = vec![
        UnitSourceDescriptor::new(root, path, source),
        UnitSourceDescriptor::new("koven-std", RESULT_PATH, result),
    ];
    let (mut names, types) = standard_environments();
    names.authorize_builtin_source(&sources, result).unwrap();
    append_builtin_display(&mut sources, &mut descriptors, &mut names, "koven-std").unwrap();
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    assert!(
        snapshot.names().diagnostics().is_empty(),
        "{label}: {:?}",
        snapshot.names().diagnostics()
    );
    let sources = snapshot.sources();
    let names = snapshot.validated_names().unwrap();
    let inputs = snapshot.inputs();
    let typed = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    assert!(
        typed.diagnostics().is_empty(),
        "{label}: {:?}",
        typed.diagnostics()
    );
    complete_compilation_unit_types(sources, &inputs, names, &types, &typed)
        .unwrap_or_else(|error| panic!("{label}: final type admission failed: {error:?}"));
    let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &types, typed)
        .unwrap()
        .into_result()
        .expect("conformance programs use the basic Unit capability");
    assert!(
        owned.diagnostics().is_empty(),
        "{label}: {:?}",
        owned.diagnostics()
    );
    let owned = owned
        .validate()
        .unwrap_or_else(|owned| panic!("{label}: deferred ownership: {:?}", owned.deferred()));
    let view =
        owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned).unwrap();
    let (program, entry) = lower_owned_unit_with_entry(&view, main_entry(names, source))
        .unwrap_or_else(|error| panic!("{label}: actual Unit lowering failed: {error:?}"));
    let original = render_verified_program_with_entry(&program, entry).unwrap();
    fs::write(directory.join("raw.ll"), &original).unwrap();
    let context = Context::create();
    let buffer = MemoryBuffer::create_from_memory_range_copy(original.as_bytes(), label);
    let module = context.create_module_from_ir(buffer).unwrap();
    let functions = mark_address_sanitizer(&context, &module);
    module.verify().unwrap();
    fs::write(
        directory.join("asan.ll"),
        module.print_to_string().to_bytes(),
    )
    .unwrap();
    fs::write(directory.join("functions.txt"), functions.join("\n")).unwrap();
}

fn main_entry(
    names: &lang_frontend::name_resolution::ValidatedCompilationUnitNames,
    source: lang_frontend::source::SourceId,
) -> lang_frontend::name_resolution::DeclarationId {
    let entries = names
        .names()
        .index()
        .declarations()
        .iter()
        .filter(|declaration| {
            declaration.name() == "main"
                && declaration.kind() == SymbolKind::Function
                && declaration.name_span().source_id() == source
        })
        .collect::<Vec<_>>();
    let [entry] = entries.as_slice() else {
        panic!("exactly one real program main is required")
    };
    entry.id()
}
