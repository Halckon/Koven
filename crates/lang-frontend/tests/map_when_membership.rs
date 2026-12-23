//! Real Unit type and ownership evidence for Map when selector completion.
use lang_frontend::{
    lexer::lex,
    name_resolution::{
        SourceUnitInput, SymbolKind, UnitReferenceTarget, index_compilation_unit,
        resolve_compilation_unit_names,
    },
    ownership_checking::{UnitDropPoint, UnitDropTarget, check_compilation_unit_ownership},
    parser::{Expression, WhenCondition, parse_file},
    source::SourceMap,
    type_checking::{
        BuiltinType, FinalTypeAdmissionError, UnitExpressionId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

#[derive(Clone, Copy)]
enum Expected {
    Membership {
        negated: bool,
        temporary: bool,
        named_last_use: bool,
    },
    ExitingRhs,
    InvalidKey,
    BorrowedString {
        negated: bool,
        admitted: bool,
    },
}

fn observe(text: &str, expected: Expected) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("when-map.ko", text).unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    let ast = parsed.ast();
    let [(control, node)] = ast
        .expressions()
        .iter()
        .filter(|(_, node)| matches!(node.payload(), Expression::When { .. }))
        .collect::<Vec<_>>()[..]
    else {
        panic!("exactly one original when");
    };
    let Expression::When {
        subject: Some(subject),
        entries,
        ..
    } = node.payload()
    else {
        panic!("actual subjectful when");
    };
    let [
        WhenCondition::Contains {
            expression: receiver,
            ..
        },
    ] = entries[0].conditions.as_slice()
    else {
        panic!("actual membership selector");
    };
    let (environment, types) = standard_environments();
    for input in [
        SourceUnitInput::new("root", "when-map.ko", source, &parsed),
        SourceUnitInput::memory_document(source, &parsed),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .expect("valid actual names");
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        let unit = names.names().index().source_units()[0].id();
        let control = UnitExpressionId::new(unit, control);
        let subject = UnitExpressionId::new(unit, *subject);
        let receiver = UnitExpressionId::new(unit, *receiver);
        let point = UnitDropPoint::WhenComparisonCompleted {
            control,
            entry: 0,
            alternative: 0,
        };
        let fact = raw.map_when_membership(control, 0, 0);
        let complete = complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw);
        assert!(
            raw.map_contains_calls().is_empty(),
            "never publish a synthetic binary/call"
        );
        assert!(raw.map_when_membership(control, 0, 1).is_none());
        assert!(raw.map_when_membership(control, 1, 0).is_none());
        assert!(raw.map_when_membership(subject, 0, 0).is_none());
        if matches!(expected, Expected::InvalidKey) {
            assert!(fact.is_none(), "recovery has no executable selector");
            let Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) = complete else {
                panic!("expected original key mismatch");
            };
            let [diagnostic] = diagnostics.as_slice() else {
                panic!("one mismatch");
            };
            assert_eq!(diagnostic.code().to_string(), "L0084");
            assert_eq!(
                diagnostic.primary_span(),
                ast.expressions().get(subject.expression()).unwrap().span()
            );
            continue;
        }
        assert!(
            complete
                .expect("actual final type admission")
                .is_same_analysis(&raw)
        );
        match expected {
            Expected::Membership { negated, .. } => {
                let fact = fact.expect("real Map membership");
                assert_eq!(
                    (fact.control(), fact.entry(), fact.alternative()),
                    (control, 0, 0)
                );
                assert_eq!(
                    (fact.subject(), fact.receiver(), fact.negated()),
                    (subject, receiver, negated)
                );
                assert_eq!(
                    raw.types().builtin(BuiltinType::Long),
                    Some(fact.key_type())
                );
                assert_eq!(raw.expression_type(subject), Some(fact.key_type()));
                assert_eq!(raw.expression_type(receiver), Some(fact.map_type()));
            }
            Expected::BorrowedString { negated, admitted } => {
                if admitted {
                    let fact = fact.expect("actual borrowed String selector");
                    let (key, map) = fact
                        .borrowed_formals()
                        .expect("two source-qualified formals");
                    assert_eq!(fact.negated(), negated);
                    assert_eq!(
                        raw.types().builtin(BuiltinType::String),
                        Some(fact.key_type())
                    );
                    for (id, symbol) in [(subject, key), (receiver, map)] {
                        let span = ast.expressions().get(id.expression()).unwrap().span();
                        let [reference] = names.names().references_at(unit, span) else {
                            panic!("one formal reference");
                        };
                        assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(symbol));
                    }
                } else {
                    assert!(fact.is_none(), "no authenticated shared selector");
                }
            }
            Expected::ExitingRhs => assert!(fact.is_none(), "no completed membership"),
            Expected::InvalidKey => unreachable!(),
        }
        let typed = raw.validate().expect("valid types");
        let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
            .expect("actual ownership");
        assert!(owned.is_compatible_with(&typed));
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        if matches!(
            expected,
            Expected::BorrowedString {
                admitted: false,
                ..
            }
        ) {
            assert!(owned.deferred().iter().any(|fact|
                fact.reason() == lang_frontend::ownership_checking::OwnershipDeferredReason::StringWhenComparisonLifetime));
            continue;
        }
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
        let receiver_rows = owned
            .drops()
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Temporary(receiver))
            .collect::<Vec<_>>();
        if let Expected::Membership {
            temporary: true, ..
        } = expected
        {
            let [row] = receiver_rows[..] else {
                panic!("exactly one receiver drop");
            };
            assert_eq!(row.point(), point);
            assert_eq!(
                owned
                    .drops()
                    .iter()
                    .filter(|drop| drop.point() == point)
                    .count(),
                1
            );
            if let Expression::Group { expression: inner } = ast
                .expressions()
                .get(receiver.expression())
                .unwrap()
                .payload()
            {
                let inner = UnitExpressionId::new(unit, *inner);
                assert!(
                    !owned
                        .drops()
                        .iter()
                        .any(|drop| drop.target() == UnitDropTarget::Temporary(inner))
                );
            }
            assert_eq!(
                row.value_origin(),
                ast.expressions().get(receiver.expression()).unwrap().span()
            );
        } else {
            assert!(receiver_rows.is_empty());
            let completed = owned
                .drops()
                .iter()
                .filter(|row| row.point() == point)
                .collect::<Vec<_>>();
            if let Expected::Membership {
                named_last_use: true,
                ..
            } = expected
            {
                let [row] = completed.as_slice() else {
                    panic!("one named Map last use");
                };
                let receiver_span = ast.expressions().get(receiver.expression()).unwrap().span();
                let [reference] = names.names().references_at(unit, receiver_span) else {
                    panic!("one actual named Map receiver reference");
                };
                let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
                    panic!("selector receiver resolves to its local declaration");
                };
                assert_eq!(symbol.source_unit(), unit);
                assert_eq!(row.target(), UnitDropTarget::Named(*symbol));
                let declaration = names.names().source_units()[unit.index()]
                    .resolution()
                    .symbols()
                    .iter()
                    .find(|candidate| candidate.id() == symbol.symbol())
                    .expect("real local declaration marker");
                assert_eq!(declaration.kind(), SymbolKind::Variable);
                assert_ne!(declaration.span(), receiver_span);
                assert_eq!(declaration.span().source_id(), source);
                assert_eq!(row.value_origin(), declaration.span());
            } else {
                assert!(completed.is_empty());
            }
        }
    }
}

#[test]
fn map_when_membership_authenticates_original_sites_and_normal_cleanup() {
    observe(
        "fun table(): Map<Long, Int> = mapOf<Long, Int>()\n\
         fun probe(k: Long): Boolean = when (k) { in table() -> true; else -> false }",
        Expected::Membership {
            negated: false,
            temporary: true,
            named_last_use: false,
        },
    );
    observe(
        "fun probe(k: Long, table: Map<Long, Int>): Boolean = \
         when (k) { !in table -> true; else -> false }",
        Expected::Membership {
            negated: true,
            temporary: false,
            named_last_use: false,
        },
    );
    observe(
        "fun probe(k: Long): Boolean { return when (k) { in (return false) -> true; else -> false } }",
        Expected::ExitingRhs,
    );
    observe(
        "fun probe(k: Int, table: Map<Long, Int>): Boolean = \
         when (k) { in table -> true; else -> false }",
        Expected::InvalidKey,
    );
}

#[test]
fn map_when_subject_default_literal_type_is_not_contextualized_by_the_selector() {
    for text in [
        "fun probe(table: Map<Long, Int>): Boolean = when (1) { in table -> true; else -> false }",
        "fun probe(table: Map<Long, Int>): Boolean { \
         val key = 1; return when (key) { in table -> true; else -> false } }",
    ] {
        observe(text, Expected::InvalidKey);
    }
}

#[test]
fn map_when_membership_preserves_grouped_and_named_receiver_liveness() {
    observe(
        "fun table(): Map<Long, Int> = mapOf<Long, Int>()\n\
         fun probe(k: Long, stop: Boolean): Boolean { return when (k) { \
             in (if (stop) { return false } else { table() }) -> true; \
             !in 1L..2L -> false; else -> true } }",
        Expected::Membership {
            negated: false,
            temporary: true,
            named_last_use: false,
        },
    );
    for (body, named_last_use) in [("true", true), ("table.size > 0", false)] {
        observe(
            &format!(
                "fun probe(k: Long): Boolean {{ val table = mapOf<Long, Int>(); \
                      return when (k) {{ in table -> {body}; else -> false }} }}"
            ),
            Expected::Membership {
                negated: false,
                temporary: false,
                named_last_use,
            },
        );
    }
}

#[test]
fn borrowed_string_map_when_authenticates_actual_incoming_names_only() {
    for (mode, negated, admitted) in [
        ("borrow ", false, true),
        ("borrow ", true, true),
        ("own ", false, false),
    ] {
        let relation = if negated { "!in" } else { "in" };
        observe(
            &format!(
                "fun f({mode}word: String, table: Map<String, Int>): Boolean = when (word) {{ {relation} table -> true; else -> false }}"
            ),
            Expected::BorrowedString { negated, admitted },
        );
    }
}

/// Scope tests deliberately inspect the actual typed selector, not an inferred
/// native route. Lambda borrowing has its own lifetime/admission boundary.
#[test]
fn borrowed_string_map_when_does_not_publish_outer_or_nonformal_operands() {
    let cases = [
        (
            "fun f(borrow word: String, table: Map<String, Int>): Boolean { val nested: () -> Boolean = { when (word) { in table -> true; else -> false } }; return when (word) { in table -> true; else -> false } }",
            1,
        ),
        (
            "fun f(borrow word: String, table: Map<String, Int>): Boolean { val nested: (String) -> Boolean = { key -> when (key) { in table -> true; else -> false } }; return false }",
            0,
        ),
        (
            "fun f(borrow word: String, own table: Map<String, Int>): Boolean = when (word) { in table -> true; else -> false }",
            0,
        ),
        (
            "fun f(borrow word: String, inout table: MutableMap<String, Int>): Boolean = when (word) { in table -> true; else -> false }",
            0,
        ),
        (
            "fun f(borrow word: String, table: Map<String, Int>): Boolean = when ((word)) { in table -> true; else -> false }",
            0,
        ),
        (
            "fun f(borrow word: String, table: Map<String, Int>): Boolean = when (word) { in (table) -> true; else -> false }",
            0,
        ),
        (
            "fun f(borrow word: String, table: Map<String, Int>): Boolean = when (word) { in table, !in table -> true; else -> false }",
            0,
        ),
    ];
    for (text, expected) in cases {
        let mut sources = SourceMap::new();
        let source = sources.add_source("when-map.ko", text).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(
            parsed.diagnostics().is_empty(),
            "{text}: {:?}",
            parsed.diagnostics()
        );
        let (environment, types) = standard_environments();
        for input in [
            SourceUnitInput::new("root", "when-map.ko", source, &parsed),
            SourceUnitInput::memory_document(source, &parsed),
        ] {
            let inputs = [input];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
                .unwrap()
                .validate()
                .expect("actual names");
            let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
            let unit = names.names().index().source_units()[0].id();
            let mut admitted = Vec::new();
            for (id, node) in parsed.ast().expressions().iter() {
                if let Expression::When { entries, .. } = node.payload() {
                    for (entry, arm) in entries.iter().enumerate() {
                        for alternative in 0..arm.conditions.len() {
                            if raw
                                .map_when_membership(
                                    UnitExpressionId::new(unit, id),
                                    entry,
                                    alternative,
                                )
                                .is_some()
                            {
                                admitted.push(node.span().start());
                            }
                        }
                    }
                }
            }
            assert_eq!(admitted.len(), expected, "{text}");
            if expected == 1 {
                assert_eq!(
                    admitted[0],
                    text.rfind("when (word)").unwrap(),
                    "only the enclosing declaration's actual formals qualify"
                );
            }
        }
    }
}
