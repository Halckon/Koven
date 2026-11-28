//! Verify the checked nested return with the existing Refine emitter, not an ABI adapter.
use super::*;
use crate::ssa::{unit_lower::lower_owned_unit_with_entry, unit_lower_test_support::parsed};
use lang_frontend::{
    name_resolution::{
        UnitReferenceTarget, index_compilation_unit, resolve_compilation_unit_names,
    },
    ownership_checking::{
        UnitLoanTarget, check_compilation_unit_ownership, owned_compilation_unit_view,
    },
    type_checking::{
        UnitExpressionId, check_compilation_unit_types, complete_compilation_unit_types,
    },
};

const SOURCE: &str = r#"
fun view(value: String): borrow String from value = value
fun wrap(source: String): borrow String from source = view(view(source))
fun observe(value: String): Unit { println(value) }
fun consume(own value: String): Unit { println(value) }
fun entry(): Unit {
    val owned = "real source".clone()
    observe(wrap(owned))
    consume(owned)
}
"#;

#[test]
fn ordinary_nested_string_return_uses_real_result_twice() {
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "nested-return.ko", SOURCE);
        let inputs = [if rooted {
            SourceUnitInput::new("nested-return", "nested-return.ko", source, &file)
        } else {
            SourceUnitInput::memory_document(source, &file)
        }];
        let (environment, types) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let unit = index
            .source_units()
            .iter()
            .find(|u| u.source_id() == source)
            .unwrap()
            .id();
        let locate = |needle| {
            let [(id, node)] = file
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()).ok() == Some(needle))
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique actual expression {needle}")
            };
            (UnitExpressionId::new(unit, id), node.span())
        };
        let selected = [
            locate("view(view(source))").0,
            locate("view(source)").0,
            locate("source").0,
        ];
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let root = names
            .names()
            .references()
            .iter()
            .find_map(|row| {
                if row.source_unit() == unit
                    && row.span() == locate("source").1
                    && let UnitReferenceTarget::Symbol(id) = row.target()
                {
                    Some(*id)
                } else {
                    None
                }
            })
            .expect("real inherited entry reference");
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &typed).unwrap();
        let typed = typed.validate().unwrap();
        let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
            .unwrap()
            .validate()
            .unwrap_or_else(|rejected| panic!("rooted={rooted}: {:?}", rejected.diagnostics()));
        let facts = owned.ownership();
        assert!(facts.borrow_return_origins().iter().any(|row| row.expression() == selected[0]
            && matches!(row.origin(), UnitLoanTarget::Place(place) if place.is_root() && place.root() == root)));
        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned).unwrap();
        let entry = index
            .declarations()
            .iter()
            .find(|d| d.source_unit() == unit && d.name() == "entry")
            .unwrap()
            .id();
        let (program, entry) = lower_owned_unit_with_entry(&view, entry).unwrap_or_else(|error| {
            panic!(
                "ordinary assembly rooted={rooted}: {error:?}: {:?}",
                error.span.and_then(|span| sources.slice(span).ok())
            )
        });
        verify_program(&program).unwrap();

        let module = program.module(entry.module()).unwrap();
        let wrap = module
            .functions
            .iter()
            .find(|f| f.name.contains("wrap"))
            .unwrap();
        assert_eq!(wrap.borrow_return, Some(0));
        let [EntityId::Loan(entry_loan)] = wrap.blocks[0].parameters.as_slice() else {
            panic!("one real inherited entry loan")
        };
        let [inner, outer] = wrap
            .instructions
            .iter()
            .filter(|i| matches!(i.operation, Operation::BorrowCall { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("two actual borrow-return calls: {wrap:?}")
        };
        let [EntityId::Loan(inner_result)] = inner.results.as_slice() else {
            panic!("real inner result")
        };
        let [EntityId::Loan(outer_result)] = outer.results.as_slice() else {
            panic!("real outer result")
        };
        let direct_view = |i: &Instruction, expected_source| {
            let Operation::BorrowCall {
                callee,
                arguments,
                source,
            } = &i.operation
            else {
                unreachable!()
            };
            assert!(module.function(*callee).unwrap().name.contains("view"));
            assert_eq!(*source, expected_source);
            assert_eq!(arguments, &[EntityId::Loan(expected_source)]);
        };
        direct_view(inner, *entry_loan);
        direct_view(outer, *inner_result);
        assert_eq!(inner.origin.span(), locate("view(source)").1);
        assert_eq!(outer.origin.span(), locate("view(view(source))").1);
        assert!(inner.id.index() < outer.id.index());
        assert_ne!(entry_loan, inner_result);
        assert_ne!(inner_result, outer_result);
        assert!(!wrap.instructions.iter().any(|i| matches!(i.operation,
            Operation::BorrowEnd { loan } if [*entry_loan, *inner_result, *outer_result].contains(&loan)
        )));
        assert!(
            !wrap.instructions.iter().any(|i| matches!(
                i.operation,
                Operation::BorrowBegin { .. }
                    | Operation::SharedReborrow { .. }
                    | Operation::Drop { .. }
            )),
            "no copied or replacement borrowed storage"
        );
        let returns: Vec<_> = wrap
            .blocks
            .iter()
            .filter_map(|b| match b.terminator.as_ref()?.kind {
                TerminatorKind::BorrowReturn { loan } => Some(loan),
                _ => None,
            })
            .collect();
        assert_eq!(returns, [*outer_result]);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if rooted {
            use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations};
            assert_success(
                &run_counted_allocations(&llvm, 1),
                b"real source\nreal source\n",
            );
        }
    }
}

#[test]
fn ordinary_nested_string_return_preserves_nearby_refusals() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    let plain = "fun wrap(source: String): borrow String from source = view(view(source))";
    for (replacement, code) in [
        (
            "fun wrap(source: String, other: String): borrow String from source = view(view(other))",
            "L0162",
        ),
        (
            "fun wrap(source: String): borrow String from source { return view(view(source)) }",
            "L0164",
        ),
    ] {
        let source = SOURCE
            .replace(plain, replacement)
            .replace("wrap(owned)", "wrap(owned, owned)");
        let source = if code == "L0162" {
            source
        } else {
            source.replace("wrap(owned, owned)", "wrap(owned)")
        };
        let rejected = UnitSource::analyze("nested-return-refused.ko", &source)
            .err()
            .expect("outside the exact ordinary route");
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(stage, d)| *stage == "ownership" && d.code().to_string() == code),
            "{rejected:?}"
        );
    }
}
