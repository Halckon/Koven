//! Public hosted preparation with the authentic embedded standard registry.
use super::*;
use crate::unit_build::{CheckedProducts, check_single_unit_frontend};
use lang_frontend::{
    analysis::{UnitNameSnapshot, UnitSourceDescriptor, analyze_unit_names},
    name_resolution::DeclarationId,
    ownership_checking::MixedLoopTransfer,
    parser::{FunctionBody, FunctionForm, Item, Statement},
    type_checking::{
        CompilationUnitTypes, IterationProvider, SequentialContainerKind, TypeEnvironment,
        UnitCallTarget, UnitExpressionId, UnitItemId, UnitStatementId,
    },
};

const SOURCE: &str = include_str!(
    "../../../../../conformance/refine-extended/pending/lp01_three_same_round_roots_exact.ko"
);

fn hosted(text: &str, split: bool) -> (UnitNameSnapshot, TypeEnvironment, SourceId) {
    let mut sources = SourceMap::new();
    let (mut names, mut types) = standard_environments();
    let mut descriptors = Vec::new();
    let user = if split {
        let (body, entry) = text.split_once("fun main(): Unit").unwrap();
        let work = sources
            .add_source("app/Work.ko", format!("package app\n{body}"))
            .unwrap();
        let main = sources
            .add_source(
                "app/Main.ko",
                format!("package app\nfun main(): Unit{entry}"),
            )
            .unwrap();
        descriptors.push(UnitSourceDescriptor::new("root", "app/Work.ko", work));
        descriptors.push(UnitSourceDescriptor::new("root", "app/Main.ko", main));
        work
    } else {
        let source = sources.add_source("User.ko", text).unwrap();
        descriptors.push(UnitSourceDescriptor::new("root", "User.ko", source));
        source
    };
    crate::standard_sources::append_all_standard_sources(
        &mut sources,
        &mut descriptors,
        &mut names,
        &mut types,
    )
    .unwrap();
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    assert!(
        snapshot.names().diagnostics().is_empty(),
        "{:?}",
        snapshot.names().diagnostics()
    );
    (snapshot, types, user)
}

/// Identify the actual embedded private List fold helper and trusted forward.
fn private_fold(
    snapshot: &UnitNameSnapshot,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
) -> (UnitItemId, DeclarationId, UnitExpressionId, UnitStatementId) {
    let names = snapshot.names();
    let [source] = names
        .index()
        .source_units()
        .iter()
        .filter(|source| {
            snapshot
                .sources()
                .source_name(source.source_id())
                .is_ok_and(|name| name.ends_with("koven/algorithms/transforms.ko"))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual standard transforms registry")
    };
    assert!(environment.is_trusted_extension_source(source.source_id()));
    let parsed = &snapshot.parsed_files()[source.id().index()];
    assert_eq!(parsed.source_id(), source.source_id());
    let ast = parsed.ast();
    let unwrap = |mut item| {
        while let Item::Modified { declaration, .. } = ast.items().get(item).unwrap().payload() {
            item = *declaration;
        }
        item
    };
    let [helper] = names
        .index()
        .declarations()
        .iter()
        .filter(|decl| {
            decl.source_unit() == source.id()
                && decl.name() == "foldElements"
                && snapshot
                    .sources()
                    .slice(ast.items().get(unwrap(decl.root())).unwrap().span())
                    .is_ok_and(|text| text.contains("foldElements(source: List<T>"))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual List helper")
    };
    let item = unwrap(helper.root());
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(body),
                ..
            },
        ..
    } = ast.items().get(item).unwrap().payload()
    else {
        panic!("actual helper body")
    };
    let Statement::Block { elements } = ast.statements().get(*body).unwrap().payload() else {
        panic!("actual helper block")
    };
    let [_, for_statement, _] = elements.as_slice() else {
        panic!("actual fold provider")
    };
    let statement = UnitStatementId::new(source.id(), *for_statement);
    assert_eq!(
        typed.sequential_iteration(statement).unwrap().provider(),
        IterationProvider::Sequential(SequentialContainerKind::List)
    );
    let [forward] = typed
        .calls()
        .iter()
        .filter(|call| {
            call.expression().source_unit() == source.id()
                && call.target() == UnitCallTarget::Declaration(helper.id())
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual typed trusted forward")
    };
    (
        UnitItemId::new(source.id(), item),
        helper.id(),
        forward.expression(),
        statement,
    )
}

#[test]
fn hosted_three_same_round_alternate_receipt_does_not_import_private_list_hop() {
    assert_eq!(SOURCE.matches("continue").count(), 1);
    for (keyword, transfer) in [
        ("continue", MixedLoopTransfer::Continue),
        ("break", MixedLoopTransfer::Break),
        ("return", MixedLoopTransfer::Return),
    ] {
        let text = SOURCE.replacen("continue", keyword, 1);
        for split in [false, true] {
            let (snapshot, environment, user) = hosted(&text, split);
            // This observes the actual prepared frontend product without a
            // ProjectResourceSources intake; the public native Project gate
            // remains the separate executable integration test.
            let product = if split {
                super::super::check_project_unit_frontend(&snapshot, &environment, None)
            } else {
                check_single_unit_frontend(&snapshot, &environment, user)
            }
            .expect("actual public ownership preparation");
            let CheckedProducts::PreparedMixedLoop {
                typed,
                owned,
                proof,
                final_types,
            } = &product.products
            else {
                panic!("actual prepared mixed-loop product")
            };
            let plan = proof
                .validated_plan(typed, final_types, owned)
                .expect("actual matched receipt");
            assert_eq!(plan.transfer, transfer);
            assert!(plan.same_round_peers().is_some());
            assert_eq!(
                snapshot.names().index().source_units()[plan.caller.source_unit().index()]
                    .source_id(),
                user
            );
            let facts = proof
                .scoped_facts(typed, final_types, owned)
                .expect("actual scoped retained facts");
            let (owner, helper, forward, statement) =
                private_fold(&snapshot, &environment, typed.types());
            assert_ne!(owner.source_unit(), plan.caller.source_unit());
            assert_eq!(
                facts
                    .for_private_list_hop(typed.types(), owner, helper, forward, statement)
                    .is_some(),
                transfer == MixedLoopTransfer::Continue,
                "only the old Continue proof owns the existing unrelated private hop"
            );
        }
    }
}

#[test]
fn hosted_alternate_same_caller_private_fold_is_not_newly_admitted() {
    const EXPR: &str = "listOf(1, 2, 3).fold(0) { acc, x -> acc + x }";
    let base = SOURCE.replace(
        "    println(\"done\")",
        &format!("    val sum = {EXPR}\n    println(\"${{sum}}\")\n    println(\"done\")"),
    );
    for keyword in ["break", "return"] {
        let source = base.replacen("continue", keyword, 1);
        for split in [false, true] {
            let (snapshot, environment, user) = hosted(
                &source.replace("class Guard", "import koven.algorithms.fold\nclass Guard"),
                split,
            );
            let inputs = snapshot.inputs();
            let names = snapshot.validated_names().unwrap();
            let typed =
                check_compilation_unit_types(snapshot.sources(), &inputs, names, &environment)
                    .unwrap()
                    .validate()
                    .unwrap();
            // Use actual typed invocation, not just the presence of an import.
            let [call] = typed
                .types()
                .calls()
                .iter()
                .filter(|call| {
                    let s = call.expression().source_unit();
                    if snapshot.names().index().source_units()[s.index()].source_id() != user {
                        return false;
                    }
                    let parsed = &snapshot.parsed_files()[s.index()];
                    parsed
                        .ast()
                        .expressions()
                        .get(call.expression().expression())
                        .is_ok_and(|node| snapshot.sources().slice(node.span()) == Ok(EXPR))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one real in-caller Fold invocation")
            };
            let UnitCallTarget::Declaration(target) = call.target() else {
                panic!("actual trusted forward")
            };
            assert!(
                typed
                    .types()
                    .signatures()
                    .declaration(target)
                    .unwrap()
                    .callable()
                    .unwrap()
                    .trusted_extension()
                    .is_some()
            );
            let result = if split {
                super::super::check_project_unit_frontend(&snapshot, &environment, None)
            } else {
                check_single_unit_frontend(&snapshot, &environment, user)
            };
            match result {
                Err(UnitBuildError::IncompleteOwnership) => {}
                Ok(product) => assert!(
                    !matches!(product.products, CheckedProducts::PreparedMixedLoop { .. }),
                    "alternate mixed receipt must not authorize the extra in-caller forward"
                ),
                Err(error) => panic!("unexpected diagnostic: {error}"),
            }
        }
    }
}
