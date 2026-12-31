//! The original RCB02 lexical take, observed through real Project preparation.
use super::*;
use crate::{
    project_build::{ProjectResourceSources, prepare_project_unit},
    project_command::TemporaryDirectory,
    unit_build::ResourceIntake,
};
use lang_frontend::{
    analysis::analyze_final_basic_unit_ownership,
    ownership_checking::{OwnershipDeferredReason, prepared_resource_refine_view},
    type_checking::{UnitTypeKind, complete_compilation_unit_types},
};
use std::fs;

#[test]
fn original_rcb02_lexical_callable_take_requires_exact_project_host() {
    let text = include_str!("../../../tests/native_cli/result_function_payload/residual.rs")
        .split_once("const TAKE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(text.len(), 510);
    let dir = TemporaryDirectory::create().unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("src/main.ko"), text).unwrap();
    let manifest = dir.path().join("project.toml");
    fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"result-callback-residual\"\nsource-roots = [\"src\"]\n").unwrap();
    let prepared = prepare_project_unit(&manifest, &[], false).unwrap();
    let snapshot = &prepared.snapshot;
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().unwrap();
    let project = prepared.resource_sources.as_ref().unwrap();
    let [user] = prepared.root_sources.as_slice() else {
        panic!("one actual project root");
    };
    let user = *user;
    assert_eq!(sources.source_text(user), Ok(text));
    assert_eq!(project.users.as_slice(), [user]);
    assert!(project.user_pair.is_none() && project.complementary_user_triple.is_none());
    let builtin = project.builtin_result.expect("registered builtin Result");
    assert_ne!(builtin, user);
    assert!(!project.standard.contains(&user) && project.standard.contains(&builtin));
    let other = *project.standard.iter().find(|&&id| id != builtin).unwrap();

    let raw = check_compilation_unit_types(sources, &inputs, names, &prepared.types).unwrap();
    let final_types =
        complete_compilation_unit_types(sources, &inputs, names, &prepared.types, &raw)
            .unwrap()
            .to_owned_receipt();
    let (outcome, special) = analyze_final_basic_unit_ownership(
        sources,
        &inputs,
        names,
        &prepared.types,
        raw,
        &final_types,
    )
    .unwrap();
    assert!(special.is_none());
    let (typed, owned) = outcome.into_result().unwrap();
    assert!(owned.diagnostics().is_empty());
    assert!(owned.clone().validate().is_err());
    let view =
        prepared_resource_refine_view(sources, &inputs, names, &prepared.types, &typed, &owned)
            .unwrap()
            .expect("actual sealed ownership receipt, prior to host policy");
    let row = view
        .when_resource()
        .expect("actual conditional Result receipt");
    assert!(row.has_lexical_callable_take());
    assert!(view.callers().is_empty());
    assert!(row.result_test().is_none() && row.bound_test().is_none());
    assert!(row.ordered_preceding().next().is_none());
    assert!(
        matches!(owned.deferred(), [marker] if marker.expression() == row.control() && marker.reason() == OwnershipDeferredReason::ResourceLifetime)
    );
    let caller = row.callable().source_unit();
    assert_eq!(row.original().source_id(), user);
    assert_eq!(row.root().source_unit(), caller);
    for item in [row.control(), row.payload(), row.continuation()] {
        assert_eq!(item.source_unit(), caller);
    }
    let index = names.names().index();
    assert_eq!(index.source_units()[caller.index()].source_id(), user);
    let [caller_declaration] = index
        .declarations()
        .iter()
        .filter(|decl| decl.source_unit() == caller && decl.root() == row.callable().item())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual callable owner");
    };
    assert_eq!(sources.slice(caller_declaration.name_span()), Ok("show"));
    let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().types().get(row.resource())
    else {
        panic!("actual Result nominal");
    };
    assert_eq!(
        names.names().builtin_result_declaration(),
        Some(*declaration)
    );
    let owner = &index.declarations()[declaration.index()];
    assert_eq!(owner.id(), *declaration);
    assert_ne!(owner.source_unit(), caller);
    assert_eq!(
        index.source_units()[owner.source_unit().index()].source_id(),
        builtin
    );
    assert_eq!(owner.name_span().source_id(), builtin);

    assert!(ResourceIntake::Single(user).allows(&view));
    assert!(ResourceIntake::Project(project).allows(&view));
    assert!(!ResourceIntake::Disabled.allows(&view));
    // Mutate solely the host registry, never construct or change an ownership receipt.
    for (users, pair, triple, standard, builtin_result) in [
        (
            vec![builtin],
            None,
            None,
            project.standard.clone(),
            Some(builtin),
        ),
        (
            vec![user, other],
            None,
            None,
            project.standard.clone(),
            Some(builtin),
        ),
        (
            vec![user],
            Some([user, other]),
            None,
            project.standard.clone(),
            Some(builtin),
        ),
        (
            vec![user],
            None,
            Some([user, builtin, other]),
            project.standard.clone(),
            Some(builtin),
        ),
        (vec![user], None, None, project.standard.clone(), None),
        (
            vec![user],
            None,
            None,
            project.standard.clone(),
            Some(other),
        ),
        (vec![user], None, None, vec![user, builtin], Some(builtin)),
        (vec![user], None, None, vec![other], Some(builtin)),
    ] {
        let wrong = ProjectResourceSources {
            user_pair: pair,
            complementary_user_triple: triple,
            guarded_user_quad: None,
            users,
            standard,
            production_loop_roots: project.production_loop_roots.clone(),
            builtin_result,
        };
        assert!(!ResourceIntake::Project(&wrong).allows(&view));
    }
    // SPEC-1576 enables conditional ownership checking even without the sealed Project receipt.
    let without_project =
        super::super::check_project_unit_frontend(snapshot, &prepared.types, None)
            .expect("conditional ownership admission without sealed project receipt");
    assert!(matches!(
        without_project.products,
        super::super::CheckedProducts::PreparedResource { .. }
            | super::super::CheckedProducts::Basic { .. }
    ));
    let checked =
        super::super::check_project_unit_frontend(snapshot, &prepared.types, Some(project))
            .expect("actual Project frontend admission");
    assert!(matches!(
        checked.products,
        super::super::CheckedProducts::PreparedResource { .. }
    ));
}
