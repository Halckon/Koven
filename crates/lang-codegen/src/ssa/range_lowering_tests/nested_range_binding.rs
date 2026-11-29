//! The lexical descriptor keeps both genuine returned source loans live.
use super::*;

#[cfg(target_os = "macos")]
pub(super) mod native;

const CORE: &str = "
fun first(source: List<Int>): borrow List<Int> from source = source
fun second(source: List<Int>): borrow List<Int> from source = source
fun observe(view: View<Int>) { val n = view.size }
fun consume(own source: List<Int>) {}
fun main() {
    val xs = listOf(7, 9)
    borrow val part = take(second(first(xs)), 1)
    observe(part)
    consume(xs)
}";

#[test]
fn nested_shared_list_range_binding_keeps_both_borrow_calls_until_owner_delivery() {
    let rooted = format!("package app\nimport koven.algorithms.take\n{CORE}");
    for (mut program, entry) in [memory_unit_with_entry(CORE), unit_with_entry(&rooted)] {
        let module = program.module(entry.module()).unwrap();
        let main = module.function(entry).unwrap();
        let borrowed = main
            .instructions
            .iter()
            .filter_map(|i| match (&i.operation, &i.results[..]) {
                (
                    Operation::BorrowCall {
                        callee,
                        arguments,
                        source,
                    },
                    [EntityId::Loan(result)],
                ) => Some((i.id, *callee, arguments.as_slice(), *source, *result)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [
            (first_op, first_callee, first_args, root_loan, first),
            (second_op, second_callee, second_args, upstream, second),
        ] = borrowed.as_slice()
        else {
            panic!("exact two ordinary BorrowCalls: {borrowed:?}");
        };
        assert_ne!(first_callee, second_callee);
        assert_eq!(*first_args, [EntityId::Loan(*root_loan)]);
        assert_eq!(
            (*upstream, *second_args),
            (*first, &[EntityId::Loan(*first)][..])
        );
        assert_ne!(first, second);

        let one = |predicate: &dyn Fn(&Operation) -> bool| {
            let mut found = main.instructions.iter().filter(|i| predicate(&i.operation));
            let result = found.next().expect("actual SSA operation");
            assert!(found.next().is_none());
            result
        };
        let root_begin = main
            .instructions
            .iter()
            .find(|i| i.results == [EntityId::Loan(*root_loan)])
            .unwrap();
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = root_begin.operation
        else {
            panic!("ordinary shared loan begins at the owned List place")
        };
        let owner = main
            .instructions
            .iter()
            .find_map(|i| match i.operation {
                Operation::RootPlace { owner } if i.results == [EntityId::Place(place)] => {
                    Some(owner)
                }
                _ => None,
            })
            .unwrap();
        let range =
            one(&|op| matches!(op, Operation::RangeCall { source, .. } if source == second));
        let [EntityId::Value(view), EntityId::Loan(protecting)] = range.results.as_slice() else {
            panic!("real descriptor and protecting loan");
        };
        let place = one(&|op| matches!(op, Operation::RootPlace {owner} if owner == view));
        let [EntityId::Place(metadata)] = place.results.as_slice() else {
            panic!("metadata place")
        };
        let meta_loan = one(
            &|op| matches!(op, Operation::BorrowBegin {place, kind: LoanKind::Shared} if place == metadata),
        );
        let [borrowed_metadata] = meta_loan.results.as_slice() else {
            panic!("metadata loan")
        };
        let observe = one(
            &|op| matches!(op, Operation::DirectCall {arguments, ..} if arguments == &[*borrowed_metadata]),
        );
        let end = one(
            &|op| matches!(op, Operation::RangeEnd { view: actual, source } if actual == view && source == protecting),
        );
        let borrow_end =
            |loan| one(&|op| matches!(op, Operation::BorrowEnd {loan: actual} if *actual == loan));
        let second_end = borrow_end(*second);
        let consumed = one(
            &|op| matches!(op, Operation::DirectCall { arguments, .. } if arguments == &[EntityId::Value(owner)]),
        );
        let ordered = [
            root_begin.id,
            *first_op,
            *second_op,
            range.id,
            observe.id,
            end.id,
            second_end.id,
            borrow_end(*first).id,
            borrow_end(*root_loan).id,
            consumed.id,
        ];
        let block = main.block(end.block).unwrap();
        let positions = ordered.map(|id| {
            block
                .instructions
                .iter()
                .position(|actual| *actual == id)
                .unwrap()
        });
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));

        // Move only retirement of the exact upstream loan ahead of its live
        // protecting child. Do not render the defective model.
        let (early, late) = (end.id.index(), second_end.id.index());
        let main = program
            .module_mut(entry.module())
            .unwrap()
            .function_mut(entry)
            .unwrap();
        let old = main.instructions[early].operation.clone();
        main.instructions[early].operation = main.instructions[late].operation.clone();
        main.instructions[late].operation = old;
        assert!(verify_program(&program).is_err());
    }
}

// Keep the unchanged fixture as a paired control; exercise only transparent Groups.
#[test]
fn grouped_lexical_nested_range_keeps_exact_carrier_on_ordinary_unit() {
    const CARRIER: &str = "take(second(first(xs)), 1)";
    assert_eq!(CORE.matches(CARRIER).count(), 1);
    let grouped = CORE.replacen(CARRIER, &format!("({CARRIER})"), 1);
    let mut observations = Vec::new();
    for rooted in [false, true] {
        for (name, consumer) in [("plain", CORE), ("grouped", grouped.as_str())] {
            let observation = observe_group_boundary(consumer, rooted);
            eprintln!("lexical Range {name}/{rooted}: {observation:?}");
            observations.push((name, rooted, observation));
        }
    }
    assert_eq!(observations.len(), 4);
    for (name, rooted, observation) in observations {
        assert!(
            matches!(observation, Ok((true, true, [2, 1, 1]))),
            "exact {name} route ({rooted}): {observation:?}"
        );
    }
}

fn observe_group_boundary(
    consumer: &str,
    rooted: bool,
) -> Result<(bool, bool, [usize; 3]), String> {
    use crate::ssa::{
        unit_lower,
        unit_lower_test_support::{declaration, parsed},
    };
    use lang_frontend::{
        name_resolution::{SymbolKind, index_compilation_unit, resolve_compilation_unit_names},
        ownership_checking::check_compilation_unit_ownership,
        type_checking::{check_compilation_unit_types, complete_compilation_unit_types},
    };

    let mut sources = SourceMap::new();
    let stdlib = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
    let merged = format!(
        "{}\n{consumer}",
        stdlib.strip_prefix("package koven.algorithms\n").unwrap()
    );
    let application = format!("package app\nimport koven.algorithms.take\n{consumer}");
    let (provider_source, provider) = parsed(&mut sources, "ranges.ko", stdlib);
    let text = if rooted { &application } else { &merged };
    let app_source = sources
        .add_source("main.ko", text)
        .map_err(|e| format!("source: {e:?}"))?;
    let lexed =
        lang_frontend::lexer::lex(&sources, app_source).map_err(|e| format!("lexer API: {e:?}"))?;
    if !lexed.diagnostics().is_empty() {
        return Err(format!("lexer: {:?}", lexed.diagnostics()));
    }
    let app = lang_frontend::parser::parse_file(&sources, &lexed)
        .map_err(|e| format!("parser API: {e:?}"))?;
    if !app.diagnostics().is_empty() {
        return Err(format!("parser: {:?}", app.diagnostics()));
    }
    let inputs = if rooted {
        vec![
            SourceUnitInput::new(
                "std",
                "koven/algorithms/ranges.ko",
                provider_source,
                &provider,
            ),
            SourceUnitInput::new("app", "app/main.ko", app_source, &app),
        ]
    } else {
        vec![SourceUnitInput::memory_document(app_source, &app)]
    };
    let (environment, mut types) = standard_environments();
    let authorized = if rooted { provider_source } else { app_source };
    types.authorize_range_source(&sources, authorized).unwrap();
    types
        .authorize_range_extension_source(&sources, authorized)
        .unwrap();
    let index = index_compilation_unit(&sources, &inputs).map_err(|e| format!("index: {e:?}"))?;
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .map_err(|e| format!("names API: {e:?}"))?
        .validate()
        .map_err(|e| format!("names validation: {e:?}"))?;
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
        .map_err(|e| format!("types API: {e:?}"))?;
    complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed)
        .map_err(|e| format!("final type admission: {e:?}"))?;
    let typed = typed
        .validate()
        .map_err(|e| format!("type validation: {e:?}"))?;

    let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
        .map_err(|e| format!("ownership API: {e:?}"))?;
    let diagnostics: Vec<_> = owned
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().to_string(),
                sources.slice(diagnostic.primary_span()),
                diagnostic.message(),
            )
        })
        .collect();
    if !diagnostics.is_empty() || !owned.deferred().is_empty() {
        return Err(format!(
            "ownership: {diagnostics:?}; deferred: {:?}",
            owned.deferred()
        ));
    }
    let owned = owned
        .validate()
        .map_err(|e| format!("ownership validation: {e:?}"))?;
    let bindings = owned.ownership().borrow_results().bindings();
    let checked_binding = bindings.len() == 1;
    let packet = if let [binding] = bindings {
        owned
            .nested_range_binding(binding.binding())
            .is_some_and(|receipt| {
                let [carrier, second, first] = receipt.source_chain();
                let authored = app
                    .ast()
                    .expressions()
                    .get(binding.initializer().expression())
                    .unwrap();
                let actual = matches!(
                    authored.payload(),
                    lang_frontend::parser::Expression::Group { expression }
                        if *expression == carrier.call().expression()
                ) || binding.initializer() == carrier.call();
                actual
                    && binding.source_loan() == Some(carrier)
                    && carrier.argument() == second.call()
                    && second.argument() == first.call()
            })
    } else {
        false
    };
    let entry = if rooted {
        declaration(&names, "app", "main")
    } else {
        names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "main" && d.kind() == SymbolKind::Function)
            .unwrap()
            .id()
    };
    let (program, entry) = unit_lower::lower_scalar_unit_with_entry(
        &sources, &inputs, &names, &types, &typed, &owned, entry,
    )
    .map_err(|e| {
        format!(
            "ordinary lowering: {:?}, {:?}; binding={checked_binding}, packet={packet}",
            e.kind,
            e.span.and_then(|span| sources.slice(span).ok())
        )
    })?;
    verify_program(&program).map_err(|e| format!("SSA verification: {e:?}; packet={packet}"))?;
    crate::llvm::render_verified_program_with_entry(&program, entry)
        .map_err(|e| format!("LLVM entry: {e:?}; packet={packet}"))?;
    let caller = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap();
    let mut shape = [0, 0, 0];
    for instruction in &caller.instructions {
        match instruction.operation {
            Operation::BorrowCall { .. } => shape[0] += 1,
            Operation::RangeCall { .. } => shape[1] += 1,
            Operation::RangeEnd { .. } => shape[2] += 1,
            _ => {}
        }
    }
    Ok((checked_binding, packet, shape))
}
