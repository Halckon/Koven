//! Ordinary source controls for static companion callable lowering.

use lang_frontend::type_checking::{UnitCallTarget, complete_compilation_unit_types};

use super::*;

struct Fixture {
    sources: SourceMap,
    source: SourceId,
    parsed: ParsedFile,
    names: ValidatedCompilationUnitNames,
    environment: TypeEnvironment,
    typed: ValidatedCompilationUnitTypes,
    owned: ValidatedCompilationUnitOwnership,
}

impl Fixture {
    fn new(text: &str) -> Self {
        let mut sources = SourceMap::new();
        let (source, parsed) = parsed(&mut sources, "main.ko", text);
        let inputs = [SourceUnitInput::new("root", "main.ko", source, &parsed)];
        let (name_environment, environment) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).expect("real compilation index");
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
            .expect("ordinary names")
            .validate()
            .expect("valid names");
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &environment)
            .expect("ordinary types")
            .validate()
            .expect("valid types");
        assert!(typed.types().diagnostics().is_empty());
        complete_compilation_unit_types(&sources, &inputs, &names, &environment, typed.types())
            .expect("companion source remains fully admitted by the Unit frontend");
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &environment, &typed)
                .expect("ordinary ownership")
                .validate()
                .expect("valid ownership");
        Self {
            sources,
            source,
            parsed,
            names,
            environment,
            typed,
            owned,
        }
    }

    fn inputs(&self) -> [SourceUnitInput<'_>; 1] {
        [SourceUnitInput::new(
            "root",
            "main.ko",
            self.source,
            &self.parsed,
        )]
    }

    fn entry(&self) -> DeclarationId {
        self.names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.name() == "main")
            .expect("real entry declaration")
            .id()
    }
}

#[test]
fn selected_companion_calls_emit_native_object() {
    const SCALAR: &str = r#"class Factory { companion { fun identity(value: Int): Int = value } }
fun main(): Unit {
    val result = Factory.identity(7)
    if (result == 7) { println("factory") }
}"#;
    for (text, expected_call) in [
        (
            include_str!(
                "../../../lang-frontend/tests/fixtures/final-admission-static-recovery-0323/p28_companion.ko"
            ),
            "P.origin()",
        ),
        (
            include_str!(
                "../../../lang-frontend/tests/fixtures/final-admission-static-recovery-0323/companion_minimal.ko"
            ),
            "P.origin()",
        ),
        (SCALAR, "Factory.identity(7)"),
    ] {
        let fixture = Fixture::new(text);
        let inputs = fixture.inputs();
        let call = fixture
            .typed
            .types()
            .calls()
            .iter()
            .find(|call| {
                fixture
                    .parsed
                    .ast()
                    .expressions()
                    .get(call.expression().expression())
                    .is_ok_and(|node| fixture.sources.slice(node.span()) == Ok(expected_call))
            })
            .expect("real selected companion call");
        let UnitCallTarget::Symbol(symbol) = call.target() else {
            panic!("companion call has an actual selected Symbol");
        };
        assert!(call.receiver().is_none());
        let callable = fixture
            .typed
            .types()
            .signatures()
            .declarations()
            .iter()
            .filter_map(|signature| signature.nominal())
            .flat_map(|nominal| nominal.companion_members())
            .find(|callable| {
                callable.target()
                    == lang_frontend::type_checking::UnitCallableTarget::Symbol(symbol)
            })
            .expect("selected identity belongs to an actual companion signature");
        assert!(callable.has_body());
        assert!(callable.receiver().is_none());
        assert_eq!(
            callable.type_parameters().len(),
            call.instance().type_arguments().len()
        );
        for previous in [None, Some(b"previous object".as_slice())] {
            let directory = TestDirectory::create();
            let object = directory.join("program.o");
            if let Some(bytes) = previous {
                fs::write(&object, bytes).expect("ordinary existing output");
            }
            fs::write(directory.join("neighbor.txt"), b"ordinary neighbor").unwrap();
            let before = directory_bytes(&directory.0);
            emit_native_unit_object(
                &fixture.sources,
                &inputs,
                &fixture.names,
                &fixture.environment,
                &fixture.typed,
                &fixture.owned,
                fixture.entry(),
                &object,
            )
            .expect("selected static companion callable lowers");
            crate::test_support::assert_native_object(
                &fs::read(&object).expect("real native object"),
            );
            let neighbor_bytes = |entries: Vec<(std::ffi::OsString, Vec<u8>)>| {
                entries
                    .into_iter()
                    .filter(|(name, _)| name != "program.o")
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                neighbor_bytes(directory_bytes(&directory.0)),
                neighbor_bytes(before),
                "neighbor output bytes and directory contents"
            );
            assert_no_sibling_temporary(&directory.0);
        }
    }
}

#[test]
fn unused_companion_preserves_top_level_and_instance_native_calls() {
    let fixture = Fixture::new(
        "class Holder(val item: Int) {\n\
             companion { fun create(): Holder = Holder(1) }\n\
             fun value(): Int = item\n\
         }\n\
         fun top(): Int = 7\n\
         fun main(): Unit { val holder = Holder(1); if (holder.value() + top() == 8) { println(\"neighbors\") } }",
    );
    let inputs = fixture.inputs();
    let directory = TestDirectory::create();
    let object = directory.join("program.o");
    emit_native_unit_object(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        &fixture.typed,
        &fixture.owned,
        fixture.entry(),
        &object,
    )
    .expect("unused companion must not reject reachable ordinary functions");
    crate::test_support::assert_native_object(&fs::read(&object).expect("real native object"));
    assert_no_sibling_temporary(&directory.0);
    // This control emits an object only; it never links or launches a program.
}

#[test]
fn generic_class_companion_does_not_capture_enclosing_type_parameters() {
    for (text, expected_call, expected_type_args) in [
        (
            "class Box<T>(val item: T) {\n\
                 companion { fun other(number: Int): Int = number }\n\
             }\n\
             fun main(): Unit { if (Box.other(7) == 7) { println(\"ok\") } }",
            "Box.other(7)",
            0usize,
        ),
        (
            "class Box<T>(val item: T) {\n\
                 companion { fun <U> identity(own value: U): U = value }\n\
             }\n\
             fun main(): Unit { if (Box.identity<Int>(7) == 7) { println(\"ok\") } }",
            "Box.identity<Int>(7)",
            1usize,
        ),
    ] {
        let fixture = Fixture::new(text);
        let inputs = fixture.inputs();
        let call = fixture
            .typed
            .types()
            .calls()
            .iter()
            .find(|call| {
                fixture
                    .parsed
                    .ast()
                    .expressions()
                    .get(call.expression().expression())
                    .is_ok_and(|node| fixture.sources.slice(node.span()) == Ok(expected_call))
            })
            .expect("real selected companion call on generic class");
        let UnitCallTarget::Symbol(symbol) = call.target() else {
            panic!("companion call has an actual selected Symbol");
        };
        assert!(call.receiver().is_none());
        assert_eq!(call.instance().type_arguments().len(), expected_type_args);
        let callable = fixture
            .typed
            .types()
            .signatures()
            .declarations()
            .iter()
            .filter_map(|signature| signature.nominal())
            .flat_map(|nominal| nominal.companion_members())
            .find(|callable| {
                callable.target()
                    == lang_frontend::type_checking::UnitCallableTarget::Symbol(symbol)
            })
            .expect("selected companion signature");
        assert!(callable.receiver().is_none());
        assert_eq!(callable.type_parameters().len(), expected_type_args);
        let directory = TestDirectory::create();
        let object = directory.join("program.o");
        emit_native_unit_object(
            &fixture.sources,
            &inputs,
            &fixture.names,
            &fixture.environment,
            &fixture.typed,
            &fixture.owned,
            fixture.entry(),
            &object,
        )
        .expect("companion on generic class lowers without capturing enclosing T");
        crate::test_support::assert_native_object(&fs::read(&object).expect("real native object"));
        assert_no_sibling_temporary(&directory.0);
    }
}

fn directory_bytes(directory: &Path) -> Vec<(std::ffi::OsString, Vec<u8>)> {
    let mut entries = fs::read_dir(directory)
        .expect("owned directory")
        .map(|entry| {
            let entry = entry.expect("owned directory entry");
            assert!(
                entry.file_type().unwrap().is_file(),
                "only ordinary fixture files"
            );
            (
                entry.file_name(),
                fs::read(entry.path()).expect("whole file bytes"),
            )
        })
        .collect::<Vec<_>>();
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    entries
}
