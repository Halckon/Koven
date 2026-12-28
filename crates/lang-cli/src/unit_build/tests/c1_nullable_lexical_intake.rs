//! SPEC-1408 host policy over the one actual sealed original source receipt.
use super::*;
use crate::{
    project_build::{ProjectResourceSources, prepare_project_unit},
    project_command::TemporaryDirectory,
    unit_build::ResourceIntake,
};
use lang_frontend::{
    analysis::analyze_final_basic_unit_ownership,
    ownership_checking::prepared_resource_refine_view,
    type_checking::{
        UnitCallTarget, UnitCallableTarget, UnitTypeKind, complete_compilation_unit_types,
    },
};
use std::fs;

#[test]
fn original_c1_nullable_lexical_receipt_requires_exact_user_host() {
    // Derive the exact original empty-main source from the public regression,
    // not a synthetic receipt or separate nominal type with the same spelling.
    let test = include_str!("../../../tests/conditional_ownership_cli.rs")
        .split_once("fn asymmetric_consumption_beyond_the_null_edge_stays_deferred() {")
        .unwrap()
        .1;
    let prelude = test
        .split_once("let prelude = \"")
        .unwrap()
        .1
        .split_once("\";\n    for body in [")
        .unwrap()
        .0
        .replace("\\\n                   ", "")
        .replace("\\n", "\n")
        .replace("\\\"", "\"");
    let first = test
        .split_once("for body in [\n        \"")
        .unwrap()
        .1
        .split_once("\",\n")
        .unwrap()
        .0
        .replace("\\\"", "\"");
    assert!(test.contains(r#"format!("{prelude}{body}\nfun main(): Unit {{}}\n")"#));
    assert_eq!(
        first,
        "fun f(own o: R?, c: Boolean): Unit { if (o != null) { if (c) eat(o); println(\"mid\") } }"
    );
    let source = format!("{prelude}{first}\nfun main(): Unit {{}}\n");
    let directory = TemporaryDirectory::create().unwrap();
    fs::create_dir(directory.path().join("src")).unwrap();
    fs::write(directory.path().join("src/main.ko"), &source).unwrap();
    let manifest = directory.path().join("project.toml");
    fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"c1-lexical-intake\"\nsource-roots = [\"src\"]\n").unwrap();
    let prepared = prepare_project_unit(&manifest, &[], false).unwrap();
    let snapshot = &prepared.snapshot;
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().unwrap();
    let project = prepared.resource_sources.as_ref().unwrap();
    let [user] = prepared.root_sources.as_slice() else {
        panic!("one actual user source");
    };
    let user = *user;
    assert_eq!(sources.source_text(user), Ok(source.as_str()));
    assert_eq!(project.users.as_slice(), [user]);
    assert!(project.user_pair.is_none() && project.complementary_user_triple.is_none());
    assert!(!project.standard.contains(&user));
    let mut standards = project.standard.iter().copied().filter(|id| *id != user);
    let other = standards.next().unwrap();
    let third = standards.find(|id| *id != other).unwrap();

    let raw = check_compilation_unit_types(sources, &inputs, names, &prepared.types).unwrap();
    let final_types =
        complete_compilation_unit_types(sources, &inputs, names, &prepared.types, &raw)
            .unwrap()
            .to_owned_receipt();
    let (outcome, _) = analyze_final_basic_unit_ownership(
        sources,
        &inputs,
        names,
        &prepared.types,
        raw,
        &final_types,
    )
    .unwrap();
    let (typed, owned) = outcome.into_result().unwrap();
    assert!(owned.diagnostics().is_empty());
    let view =
        prepared_resource_refine_view(sources, &inputs, names, &prepared.types, &typed, &owned)
            .unwrap()
            .expect("actual sealed C1 source before host policy");
    let row = view
        .nullable_lexical_resource()
        .expect("only the C1 lexical subtype");
    assert!(view.callers().is_empty() && view.when_resource().is_none());
    let index = names.names().index();
    let unit = row.callable().source_unit();
    assert_eq!(index.source_units()[unit.index()].source_id(), user);
    assert_eq!(row.original().source_id(), user);
    assert_eq!(sources.slice(row.original()), Ok("o"));
    assert_eq!(row.root().source_unit(), unit);
    assert_eq!(row.call().source_unit(), unit);
    assert_eq!(
        typed.types().types().get(row.nullable_type()),
        Some(&UnitTypeKind::Nullable(row.resource()))
    );
    let Some(UnitTypeKind::Nominal {
        declaration: resource,
        ..
    }) = typed.types().types().get(row.resource())
    else {
        panic!("actual R declaration");
    };
    let UnitCallableTarget::Declaration(sink) = row.callee() else {
        panic!("actual sink declaration");
    };
    assert_eq!(
        typed.types().call(row.call()).unwrap().target(),
        UnitCallTarget::Declaration(sink)
    );
    for (id, spelling) in [(*resource, "R"), (sink, "eat")] {
        let declared = &index.declarations()[id.index()];
        assert_eq!(declared.id(), id);
        assert_eq!(declared.source_unit(), unit);
        assert_eq!(declared.name_span().source_id(), user);
        assert_eq!(sources.slice(declared.name_span()), Ok(spelling));
    }
    let [caller] = index
        .declarations()
        .iter()
        .filter(|decl| decl.source_unit() == unit && decl.root() == row.callable().item())
        .collect::<Vec<_>>()[..]
    else {
        panic!("unique actual f declaration");
    };
    assert_eq!(sources.slice(caller.name_span()), Ok("f"));
    assert_eq!(caller.name_span().source_id(), user);

    assert!(ResourceIntake::Single(user).allows(&view));
    assert!(ResourceIntake::Project(project).allows(&view));
    assert!(!ResourceIntake::Single(other).allows(&view));
    assert!(!ResourceIntake::Disabled.allows(&view));
    // Alter only the host capability, using actual registered SourceIds. No
    // synthetic ownership facts or forged source declarations are constructed.
    for (users, pair, triple, standard) in [
        (vec![other], None, None, project.standard.clone()),
        (vec![user, other], None, None, project.standard.clone()),
        (
            vec![user],
            Some([user, other]),
            None,
            project.standard.clone(),
        ),
        (
            vec![user],
            None,
            Some([user, other, third]),
            project.standard.clone(),
        ),
        (vec![user], None, None, vec![user, other, third]),
    ] {
        let wrong = ProjectResourceSources {
            user_pair: pair,
            complementary_user_triple: triple,
            guarded_user_quad: None,
            users,
            standard,
            production_loop_roots: project.production_loop_roots.clone(),
            builtin_result: project.builtin_result,
        };
        assert!(!ResourceIntake::Project(&wrong).allows(&view));
    }
}
