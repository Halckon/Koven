//! Read-only Phase 3 observation of both Unit layouts before lowering.
use crate::test_support::diagnostics::{assert_diagnostic, diagnostic, expect, failure};

use lang_frontend::{
    ast::ExpressionId,
    lexer::lex,
    name_resolution::{
        SourceUnitInput, UnitReferenceTarget, index_compilation_unit,
        resolve_compilation_unit_names,
    },
    ownership_checking::{
        UnitDropTarget, UnitIterationOwnershipPlan, check_compilation_unit_ownership,
    },
    parser::{Expression, ParsedFile, parse_file},
    source::{SourceMap, Span},
    type_checking::{
        UnitExpressionId, UnitTypeKind, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

#[derive(Debug)]
struct Observation {
    nullable_current_storage: bool,
    current_drops: usize,
}

#[test]
fn nullable_if_retest_cleanup_facts_are_observed_before_lowering() {
    let source = super::retested_after_branch_source();
    let grouped = source.replace("if (current != null)", "if (((current) != null))");
    let mut outcomes = Vec::new();
    for (case, source) in [source, grouped].iter().enumerate() {
        for rooted in [false, true] {
            diagnostic!("IF CLEANUP BEGIN case={case} rooted={rooted}");
            let outcome = observe_source(source, rooted);
            diagnostic!("IF CLEANUP OUTCOME case={case} rooted={rooted} {outcome:?}");
            outcomes.push(outcome);
        }
    }
    // All four ordinary-source entrances have been observed before checking the published Unit facts.
    // Conditional owner routing is covered by the same-source typed SSA tests.
    assert_eq!(outcomes.len(), 4);
    let observations = outcomes
        .into_iter()
        .enumerate()
        .map(|(index, outcome)| {
            outcome.unwrap_or_else(|error| {
                panic!(
                    "{}",
                    failure(format_args!(
                        "ordinary frontend prerequisites failed: case={} rooted={}: {error}",
                        index / 2,
                        index % 2 == 1
                    ))
                )
            })
        })
        .collect::<Vec<_>>();
    for observation in observations {
        assert_diagnostic!(observation.nullable_current_storage, "{observation:?}");
        assert_diagnostic!(observation.current_drops > 0, "{observation:?}");
    }
}

fn observe_source(text: &str, rooted: bool) -> Result<Observation, String> {
    let text = format!("package p\n{text}");
    let mut sources = SourceMap::new();
    let path = "p/range.ko";
    let source = sources
        .add_source(path, &text)
        .map_err(|error| format!("source: {error:?}"))?;
    diagnostic!("IF CLEANUP SOURCE rooted={rooted} id={source:?} path={path} {text:?}");
    let lexed = lex(&sources, source).map_err(|error| format!("lex API: {error:?}"))?;
    if !lexed.diagnostics().is_empty() {
        return Err(format!("lex diagnostics: {:?}", lexed.diagnostics()));
    }
    let file = parse_file(&sources, &lexed).map_err(|error| format!("parse API: {error:?}"))?;
    if !file.diagnostics().is_empty() {
        return Err(format!("parse diagnostics: {:?}", file.diagnostics()));
    }
    for (expression, node) in file.ast().expressions().iter() {
        diagnostic!(
            "IF CLEANUP AST EXPRESSION id={expression:?} span={:?} payload={:?}",
            node.span(),
            node.payload()
        );
    }
    for (statement, node) in file.ast().statements().iter() {
        diagnostic!(
            "IF CLEANUP AST STATEMENT id={statement:?} span={:?} payload={:?}",
            node.span(),
            node.payload()
        );
    }
    let (environment, types) = standard_environments();
    // Same ordinary unit analysis chain as integer_range_value_tests::lower_source.
    let inputs = [if rooted {
        SourceUnitInput::new("root", path, source, &file)
    } else {
        SourceUnitInput::memory_document(source, &file)
    }];
    let index = index_compilation_unit(&sources, &inputs)
        .map_err(|error| format!("index API: {error:?}"))?;
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .map_err(|error| format!("names API: {error:?}"))?
        .validate()
        .map_err(|error| format!("names diagnostics: {error:?}"))?;
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
        .map_err(|error| format!("types API: {error:?}"))?;
    complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed)
        .map_err(|error| format!("complete: {error:?}"))?;
    let typed = typed
        .validate()
        .map_err(|error| format!("types validation: {error:?}"))?;
    let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
        .map_err(|error| format!("ownership API: {error:?}"))?;
    diagnostic!(
        "IF CLEANUP UNIT SYMBOLS {:#?}",
        names.names().source_units()
    );
    diagnostic!(
        "IF CLEANUP UNIT REFERENCES {:#?}",
        names.names().references()
    );
    diagnostic!("IF CLEANUP UNIT TYPE TABLE {:#?}", typed.types().types());
    diagnostic!("CLEANUP UNIT ITERATION PLANS {:#?}", owned.iterations());
    print_unit_iterations(owned.iterations());
    diagnostic!(
        "IF CLEANUP UNIT STORAGE {:#?}",
        typed.types().body_symbol_types()
    );
    diagnostic!("IF CLEANUP UNIT DROPS {:#?}", owned.drops());
    diagnostic!(
        "IF CLEANUP UNIT PUBLIC CAPABILITY: UnitDropFact exposes point, target and \
         value_origin; owner/version and condition DAG are not published"
    );
    for (index, fact) in owned.drops().iter().enumerate() {
        let storage = match fact.target() {
            UnitDropTarget::Named(symbol) => typed.types().symbol_type(symbol),
            _ => None,
        };
        diagnostic!(
            "IF CLEANUP UNIT DROP index={index} point={:?} target/root={:?} \
             storage={storage:?} kind={:?} value_origin={:?} full={fact:?}",
            fact.point(),
            fact.target(),
            storage.and_then(|ty| typed.types().types().get(ty)),
            fact.value_origin(),
        );
    }
    let owned = owned
        .validate()
        .map_err(|error| format!("ownership diagnostics: {error:?}"))?;
    let (_, current_span) = current_name(&file, &text)?;
    let current = names
        .names()
        .references()
        .iter()
        .find_map(|reference| match reference.target() {
            UnitReferenceTarget::Symbol(symbol) if reference.span() == current_span => {
                Some(*symbol)
            }
            _ => None,
        })
        .ok_or_else(|| "current Name has no resolved unit symbol".to_owned())?;
    let storage = typed.types().symbol_type(current);
    let storage_kind = storage.and_then(|ty| typed.types().types().get(ty));
    diagnostic!(
        "IF CLEANUP UNIT CURRENT symbol={current:?} name_span={current_span:?} \
         storage={storage:?} kind={storage_kind:?}"
    );
    for (expression, node) in file.ast().expressions().iter() {
        if matches!(node.payload(), Expression::Name)
            && names.names().references().iter().any(|reference| {
                reference.span() == node.span()
                    && reference.target() == &UnitReferenceTarget::Symbol(current)
            })
        {
            let expression = UnitExpressionId::new(current.source_unit(), expression);
            let ty = typed.types().expression_type(expression);
            diagnostic!(
                "IF CLEANUP UNIT CURRENT NAME expression={expression:?} span={:?} \
                 type={ty:?} kind={:?}",
                node.span(),
                ty.and_then(|ty| typed.types().types().get(ty)),
            );
        }
    }
    let current_drops = owned
        .ownership()
        .drops()
        .iter()
        .filter(|fact| fact.target() == UnitDropTarget::Named(current))
        .collect::<Vec<_>>();
    diagnostic!("IF CLEANUP UNIT CURRENT DROPS symbol={current:?} {current_drops:#?}");
    Ok(Observation {
        nullable_current_storage: matches!(storage_kind, Some(UnitTypeKind::Nullable(_))),
        current_drops: current_drops.len(),
    })
}

fn current_name(file: &ParsedFile, text: &str) -> Result<(ExpressionId, Span), String> {
    // Text locates the unchanged fixture guard only. Identity and type come from the
    // actual Name AST node, its resolved symbol and that symbol's typed storage.
    let start = text
        .find("while (current != null)")
        .ok_or_else(|| "fixture has no original while guard".to_owned())?
        + "while (".len();
    file.ast()
        .expressions()
        .iter()
        .find(|(_, node)| {
            matches!(node.payload(), Expression::Name)
                && node.span().start() == start
                && node.span().end() == start + "current".len()
        })
        .map(|(expression, node)| (expression, node.span()))
        .ok_or_else(|| "fixture guard has no actual current Name node".to_owned())
}

#[test]
fn nullable_numeric_for_cleanup_facts_are_observed_before_lowering() {
    let source = super::numeric_nested_source();
    let grouped = source.replace("in 0..<2", "in ((0..<2))");
    let mut outcomes = Vec::new();
    for (case, source) in [source, grouped].iter().enumerate() {
        for rooted in [false, true] {
            diagnostic!("NUMERIC CLEANUP BEGIN case={case} rooted={rooted}");
            let outcome = observe_source(source, rooted);
            diagnostic!("NUMERIC CLEANUP OUTCOME case={case} rooted={rooted} {outcome:?}");
            outcomes.push(outcome);
        }
    }
    assert_eq!(outcomes.len(), 4);
    for outcome in outcomes {
        let observation = expect(outcome, "ordinary numeric frontend prerequisites succeed");
        assert_diagnostic!(observation.nullable_current_storage, "{observation:?}");
        assert_diagnostic!(observation.current_drops > 0, "{observation:?}");
    }
}

#[test]
fn nullable_borrowed_for_cleanup_facts_are_observed_before_lowering() {
    let relations = [
        super::borrowed_proof_cases::borrowed_for_inside_while_sources(),
        super::borrowed_proof_cases::while_inside_borrowed_for_sources(),
    ];
    let mut outcomes = Vec::new();
    for (case, source) in relations.iter().flatten().enumerate() {
        for rooted in [false, true] {
            diagnostic!("BORROWED CLEANUP BEGIN case={case} rooted={rooted}");
            let outcome = observe_source(source, rooted);
            diagnostic!("BORROWED CLEANUP OUTCOME case={case} rooted={rooted} {outcome:?}");
            outcomes.push(outcome);
        }
    }
    // Observe both relations, changing only the for source Group, before any oracle.
    assert_eq!(outcomes.len(), 8);
    for outcome in outcomes {
        let observation = expect(outcome, "ordinary borrowed frontend prerequisites succeed");
        assert_diagnostic!(observation.nullable_current_storage, "{observation:?}");
        assert_diagnostic!(observation.current_drops > 0, "{observation:?}");
    }
}

fn print_unit_iterations(plans: &[UnitIterationOwnershipPlan]) {
    diagnostic!(
        "CLEANUP UNIT ITERATION PUBLIC CAPABILITY: provider/source/root/element delivery, \
         bindings and ordered exits/actions are published; Header/Exit owner phis, \
         incoming conditions, exit conditions and their condition DAG are not published"
    );
    for plan in plans {
        let descriptor = plan.descriptor();
        let statement = descriptor.statement();
        diagnostic!(
            "CLEANUP UNIT ITERATION statement={statement:?} provider={:?} source={:?} \
             source_type={:?} source_kind={:?} source/root={:?} source_access={:?} \
             element_type={:?} element_delivery={:?} element_binding={:?}",
            descriptor.provider(),
            descriptor.source(),
            descriptor.source_type(),
            plan.source_kind(),
            plan.source(),
            plan.source_access(),
            descriptor.element_type(),
            descriptor.delivery(),
            descriptor.binding(),
        );
        for binding in plan.bindings() {
            diagnostic!(
                "CLEANUP UNIT ELEMENT statement={statement:?} symbol={:?} mode={:?}",
                binding.symbol(),
                binding.kind(),
            );
        }
        for exit in plan.exits() {
            diagnostic!(
                "CLEANUP UNIT EXIT statement={statement:?} kind={:?} point={:?} actions={:#?}",
                exit.kind(),
                exit.point(),
                exit.actions(),
            );
        }
    }
}
