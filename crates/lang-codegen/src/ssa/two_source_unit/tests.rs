use super::*;
use lang_frontend::{
    lexer::lex,
    name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    type_checking::{check_compilation_unit_types, standard_environments},
};

fn source(same_text: bool, extra: &str) -> String {
    let right = if same_text { "\"left\"" } else { "\"right\"" };
    format!(
        "fun view(source:String):borrow String from source=source\nfun consume(item:String):Unit {{println(item)}}\nfun run(left:String,right:String,rounds:Int,choose:Boolean):Unit {{var remaining=rounds;while(remaining>0){{if(choose){{borrow val a=view(left);consume(a)}}else{{borrow val b=view(right);consume(b)}};remaining=remaining-1}}}}\nfun main():Unit {{val rounds=3;val choose=false;run(\"left\",{right},rounds,choose)}}\n{extra}"
    )
}

#[test]
fn explicit_capability_checks_whole_unit_and_source_identity() {
    for same_text in [false, true] {
        let other = source(false, "").replace("run", "run_second").replace("main", "main_second").replace("fun view(source:String):borrow String from source=source\nfun consume(item:String):Unit {println(item)}\n", "");
        for extra in [
            "",
            "fun ordinary(source:String):Unit {borrow val b=view(source);val number=1+1;consume(b)}",
            other.as_str(),
        ] {
            let mut sources = SourceMap::new();
            let id = sources
                .add_source("formal.ko", source(same_text, extra))
                .unwrap();
            let parsed = parse_file(&sources, &lex(&sources, id).unwrap()).unwrap();
            let inputs = [SourceUnitInput::new("root", "formal.ko", id, &parsed)];
            let (env, types) = standard_environments();
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
                .unwrap()
                .validate()
                .unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
                .unwrap()
                .validate()
                .unwrap();
            // The original source entry, not a synthetic driver or borrowed experiment descriptor.
            let entry = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.name() == "main")
                .unwrap()
                .id();
            // Guide v0.95 (SPEC-1021 R-loop) permits loop-body borrow locals in the ordinary domain.
            assert!(
                lang_frontend::ownership_checking::check_compilation_unit_ownership(
                    &sources, &inputs, &names, &types, &typed
                )
                .unwrap()
                .validate()
                .is_ok(),
                "R-loop borrow locals are valid in the ordinary domain"
            );
            let result = prepare_two_source_unit(&sources, &inputs, &names, &types, &typed, entry);
            if extra.is_empty() {
                let unit = result.expect("bounded real source must prepare");
                assert_eq!(unit.entry, entry);
                super::super::verify::verify_program(&unit.program).unwrap();
                let directory = crate::native_tests::TestDirectory::create();
                let object = directory.join("formal.o");
                crate::emit_native_two_source_unit_object(&unit, &object).unwrap();
                crate::test_support::assert_native_object(&std::fs::read(&object).unwrap());
                assert_eq!(directory.snapshot().len(), 1);
            } else {
                assert!(matches!(result, Err(TwoSourceUnitError::Preflight(_))));
            }
            // Reusing an unrelated input collection cannot mint a capability.
            let empty: [SourceUnitInput<'_>; 0] = [];
            assert!(
                prepare_two_source_unit(&sources, &empty, &names, &types, &typed, entry).is_err()
            );
        }
    }
}

#[test]
fn explicit_capability_executes_original_object() {
    objects(false);
}

#[test]
#[ignore = "CI-only real commit failure; local compile/list only"]
fn explicit_capability_commit_failure_is_atomic() {
    assert_eq!(std::env::var("CI").as_deref(), Ok("true"));
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    objects(true);
}

fn objects(commit_failure: bool) {
    for same_text in [false, true] {
        let mut sources = SourceMap::new();
        let id = sources
            .add_source("execute.ko", source(same_text, ""))
            .unwrap();
        let parsed = parse_file(&sources, &lex(&sources, id).unwrap()).unwrap();
        let inputs = [SourceUnitInput::new("root", "execute.ko", id, &parsed)];
        let (env, types) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "main")
            .unwrap()
            .id();
        let unit =
            prepare_two_source_unit(&sources, &inputs, &names, &types, &typed, entry).unwrap();
        let directory = crate::native_tests::TestDirectory::create();
        let object = directory.join("formal.o");
        if commit_failure {
            std::fs::create_dir(&object).unwrap();
            let sentinel = object.join("keep");
            std::fs::write(&sentinel, b"old content").unwrap();
            let error = crate::emit_native_two_source_unit_object(&unit, &object).unwrap_err();
            assert_eq!(error.kind(), crate::NativeObjectErrorKind::Backend);
            assert!(error.to_string().contains("commit sibling object"));
            assert_eq!(std::fs::read(&sentinel).unwrap(), b"old content");
            assert_eq!(std::fs::read_dir(&object).unwrap().count(), 1);
            assert_eq!(
                std::fs::read_dir(object.parent().unwrap()).unwrap().count(),
                1
            );
            std::fs::remove_file(&sentinel).unwrap();
            std::fs::remove_dir(&object).unwrap();
            crate::emit_native_two_source_unit_object(&unit, &object).unwrap();
            crate::test_support::assert_native_object(&std::fs::read(&object).unwrap());
            assert_eq!(directory.snapshot().len(), 1);
            continue;
        }
        crate::emit_native_two_source_unit_object(&unit, &object).unwrap();
        let executable = directory.join("formal");
        let linked = std::process::Command::new(crate::test_support::clang())
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        super::super::native_bounded::execute_binary(
            &executable,
            if same_text {
                b"left\nleft\nleft\n"
            } else {
                b"right\nright\nright\n"
            },
        );
    }
}

#[test]
fn multiple_entries_preserve_complete_selection_and_mapping() {
    multiple_entries(false);
}

#[test]
#[ignore = "CI-only actual multi-entry object commit failure; local list only"]
fn multiple_entries_commit_failure_is_atomic() {
    assert_eq!(std::env::var("CI").as_deref(), Ok("true"));
    assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    multiple_entries(true);
}

fn multiple_entries(commit_failure: bool) {
    let other = source(false, "").replace("run", "run_second").replace("main", "main_second").replace("fun view(source:String):borrow String from source=source\nfun consume(item:String):Unit {println(item)}\n", "");
    for extra in [
        "",
        "fun ordinary(source:String):Unit {borrow val b=view(source);val number=1+1;consume(b)}",
    ] {
        let mut sources = SourceMap::new();
        let id = sources
            .add_source("multi.ko", source(false, &format!("{other}\n{extra}")))
            .unwrap();
        let parsed = parse_file(&sources, &lex(&sources, id).unwrap()).unwrap();
        let inputs = [SourceUnitInput::new("root", "multi.ko", id, &parsed)];
        let (env, types) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let named = |name| {
            names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.name() == name)
                .unwrap()
                .id()
        };
        let a = named("main");
        let b = named("main_second");
        for selection in [vec![], vec![a, a], vec![a]] {
            assert!(
                prepare_two_source_units(&sources, &inputs, &names, &types, &typed, &selection)
                    .is_err()
            );
        }
        assert!(matches!(
            prepare_two_source_unit(&sources, &inputs, &names, &types, &typed, a),
            Err(TwoSourceUnitError::Preflight(_))
        ));
        let result = prepare_two_source_units(&sources, &inputs, &names, &types, &typed, &[b, a]);
        if !extra.is_empty() {
            assert!(matches!(result, Err(TwoSourceUnitError::Preflight(_))));
            continue;
        }
        let units = result.unwrap();
        assert_ne!(units.parts(a).unwrap().2, units.parts(b).unwrap().2);
        assert_eq!(units.entries.len(), 2);
        assert_eq!(units.program.modules.len(), 1);
        assert_eq!(
            units.program.modules[0].functions.len(),
            10,
            "two shared source leaves, four arm helpers, two callers and two original entries"
        );
        let directory = crate::native_tests::TestDirectory::create();
        let output = directory.join("keep.o");
        if commit_failure {
            std::fs::create_dir(&output).unwrap();
            let sentinel = output.join("sentinel");
            std::fs::write(&sentinel, b"old").unwrap();
            let error = crate::emit_native_two_source_units_object(&units, b, &output).unwrap_err();
            assert_eq!(error.kind(), crate::NativeObjectErrorKind::Backend);
            assert!(error.to_string().contains("commit sibling object"));
            assert_eq!(std::fs::read(&sentinel).unwrap(), b"old");
            let siblings = std::fs::read_dir(output.parent().unwrap())
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect::<Vec<_>>();
            assert_eq!(siblings, vec![output.clone()]);
            assert_eq!(std::fs::read_dir(&output).unwrap().count(), 1);
            std::fs::remove_file(&sentinel).unwrap();
            std::fs::remove_dir(&output).unwrap();
            crate::emit_native_two_source_units_object(&units, b, &output).unwrap();
            crate::test_support::assert_native_object(&std::fs::read(&output).unwrap());
            continue;
        }
        std::fs::write(&output, b"sentinel").unwrap();
        assert!(
            crate::emit_native_two_source_units_object(&units, named("view"), &output).is_err()
        );
        assert_eq!(std::fs::read(&output).unwrap(), b"sentinel");
        assert_eq!(directory.snapshot().len(), 1);
        for entry in [a, b] {
            crate::emit_native_two_source_units_object(&units, entry, &output).unwrap();
            crate::test_support::assert_native_object(&std::fs::read(&output).unwrap());
        }
    }
}

#[test]
fn multiple_entries_reject_unsupported_entry() {
    let extra = "fun alias():Unit {println(\"not a bounded entry\")}";
    let mut sources = SourceMap::new();
    let id = sources
        .add_source("selection.ko", source(false, extra))
        .unwrap();
    let parsed = parse_file(&sources, &lex(&sources, id).unwrap()).unwrap();
    let inputs = [SourceUnitInput::new("root", "selection.ko", id, &parsed)];
    let (env, types) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
        .unwrap()
        .validate()
        .unwrap();
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
        .unwrap()
        .validate()
        .unwrap();
    let named = |name| {
        names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == name)
            .unwrap()
            .id()
    };
    assert!(matches!(
        prepare_two_source_units(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &[named("main"), named("alias")]
        ),
        Err(TwoSourceUnitError::UnsupportedSelection)
    ));
}

#[test]
fn named_shared_owner_entry_is_closed_and_unique() {
    let original = source(false, "");
    let literal = "val rounds=3;val choose=false;run(\"left\",\"right\",rounds,choose)";
    let named = "val text=\"same\";val rounds=3;val choose=false;run(text,text,rounds,choose)";
    for (body, expected_bytes) in [
        (named.to_owned(), Some(b"same".as_slice())),
        (named.replace("run(text,text", "run((text),\"other\""), None),
        (named.replace("val text", "var text"), None),
        (format!("{named};consume(text)"), None),
        (named.replace("same", "same\\n"), Some(b"same\n".as_slice())),
    ] {
        let mut sources = SourceMap::new();
        let id = sources
            .add_source("named.ko", original.replace(literal, &body))
            .unwrap();
        let parsed = parse_file(&sources, &lex(&sources, id).unwrap()).unwrap();
        let inputs = [SourceUnitInput::new("root", "named.ko", id, &parsed)];
        let (env, types) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &env)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "main")
            .unwrap()
            .id();
        let result = prepare_two_source_unit(&sources, &inputs, &names, &types, &typed, entry);
        let Some(expected_bytes) = expected_bytes else {
            assert!(
                matches!(result, Err(TwoSourceUnitError::UnsupportedSelection)),
                "body={body}; actual={:?}",
                result.as_ref().err()
            );
            continue;
        };
        let unit = result.unwrap_or_else(|error| panic!("body={body}; error={error:?}"));
        // Guide v0.95 (SPEC-1021 R-loop) permits loop-body borrow locals in the ordinary domain.
        assert!(
            lang_frontend::ownership_checking::check_compilation_unit_ownership(
                &sources, &inputs, &names, &types, &typed
            )
            .unwrap()
            .validate()
            .is_ok(),
            "R-loop borrow locals are valid in the ordinary ownership domain"
        );
        use super::super::model::Operation;
        let function = unit.program.modules[0].function(unit.function).unwrap();
        let count = |predicate: fn(&Operation) -> bool| {
            function
                .instructions
                .iter()
                .filter(|i| predicate(&i.operation))
                .count()
        };
        assert_eq!(count(|op| matches!(op, Operation::StringLiteral { .. })), 1);
        assert_eq!(count(|op| matches!(op, Operation::BorrowBegin { .. })), 4);
        assert_eq!(count(|op| matches!(op, Operation::BorrowEnd { .. })), 4);
        assert_eq!(count(|op| matches!(op, Operation::Drop { .. })), 1);
        use super::super::model::EntityId;
        let literal = function
            .instructions
            .iter()
            .find(|i| matches!(i.operation, Operation::StringLiteral { .. }))
            .unwrap();
        let Operation::StringLiteral { bytes, .. } = &literal.operation else {
            unreachable!("selected string literal")
        };
        assert_eq!(bytes.as_slice(), expected_bytes, "body={body}");
        let [EntityId::Value(owner)] = literal.results.as_slice() else {
            panic!("one string owner")
        };
        let root = function
            .instructions
            .iter()
            .find(|i| matches!(i.operation,Operation::RootPlace{owner:o} if o==*owner))
            .unwrap();
        let [EntityId::Place(place)] = root.results.as_slice() else {
            panic!("one string root")
        };
        let loans: Vec<_> = function
            .instructions
            .iter()
            .filter(|i| matches!(i.operation,Operation::BorrowBegin{place:p,..} if p==*place))
            .collect();
        assert_eq!(loans.len(), 2);
        assert_ne!(loans[0].results, loans[1].results);
        let actual_drop = function
            .instructions
            .iter()
            .find(|i| matches!(i.operation, Operation::Drop { .. }))
            .unwrap();
        assert_eq!(actual_drop.operation, Operation::Drop { owner: *owner });
        super::super::verify::verify_program(&unit.program).unwrap();
    }
}
mod shared_entries;
mod validation_errors;

mod combined_entries;

mod distinct_named;

mod mixed_owner;

mod static_strings;

mod declaration_order;

mod parameter_roles;

mod named_arguments;

mod integer_literals;

mod scalar_origin;

mod direct_scalars;

mod expression_entry;

mod two_call_entry;

mod shared_owner_pair;

mod shared_mixed_pair;

mod staggered_owners;

mod late_initialization;

mod occurrence_bindings;

mod distinct_callees;

mod shared_distinct_callees;

mod shared_mixed_distinct;

mod staggered_distinct;

mod late_distinct;

mod joint_final_named;

mod joint_final_distinct;

mod late_temp_shared;

mod early_temp_shared;

mod different_late_temp_shared;

mod final_types;

mod multi_file_entries;
