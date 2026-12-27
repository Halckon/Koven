//! Ordinary two-field Map provider: original CLI source, exact root and loans.
use super::*;
use crate::ssa::{
    model::{EntityId, LoanKind as SsaLoanKind, Operation, Origin},
    unit_lower::lower_scalar_unit_with_entry,
    unit_lower_test_support::{analyze, parsed},
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::{SourceUnitInput, SymbolKind},
    source::SourceMap,
    type_checking::standard_environments,
};

const CLI: &str = include_str!("../../../../../../lang-cli/tests/project_cli/map_borrow_return.rs");
const PAIR: &str = include_str!("../../../../../../lang-std/koven/core/pair.ko");

#[test]
fn stable_nested_map_field_requires_its_exact_root_path_and_retires_each_loan() {
    let original = CLI
        .split_once("const NESTED_FIELD_CHILD: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let parent_only = original.replace(
        "        borrow val child = parent\n        println(child)",
        "        println(parent)",
    );
    assert_ne!(parent_only, original);
    for (with_child, source) in [(false, parent_only.as_str()), (true, original)] {
        let mut sources = SourceMap::new();
        let (user_id, file) = parsed(&mut sources, "map-field-child.ko", source);
        let (pair_id, pair) = parsed(&mut sources, "koven-std/koven/core/pair.ko", PAIR);
        // The exact authored programs need the actual standard Pair support file.
        let inputs = [
            SourceUnitInput::new("single", "map-field-child.ko", user_id, &file),
            SourceUnitInput::new("koven-std", "koven/core/pair.ko", pair_id, &pair),
        ];
        let (mut env, types) = standard_environments();
        env.authorize_pair_source(&sources, pair_id).unwrap();
        let (names, typed, owned) = analyze(&sources, &inputs, &env, &types);
        let facts = owned.ownership();
        let t = typed.types();
        let [parent] = facts
            .borrow_results()
            .bindings()
            .iter()
            .filter(|binding| binding.source_loan().is_some())
            .collect::<Vec<_>>()[..]
        else {
            panic!("one original Map parent");
        };
        let parent_source = parent.source_loan().unwrap();
        let UnitLoanTarget::Place(place) = parent.origin() else {
            panic!("original canonical source is a stable place");
        };
        let Some([first, second]) = place.as_field_path() else {
            panic!("exact two-field path, not indexed or root-only");
        };
        let operand = parent_source.argument();
        assert_eq!(
            sources.slice(
                file.ast()
                    .expressions()
                    .get(operand.expression())
                    .unwrap()
                    .span()
            ),
            Ok("table.bucket.values")
        );
        let formed = facts.formed_owned_locals();
        let path = |root, fields: &[UnitSymbolId]| {
            stable_owned_field_path(&file, &names, t, formed, operand, root, fields)
        };
        assert!(path(place.root(), &[*first, *second]));
        // Swap or truncate the real field identities rather than fabricate a
        // type or mutate ownership to grant a positive result.
        assert!(!path(place.root(), &[*second, *first]));
        assert!(!path(place.root(), &[*second]));
        let wrong_root = formed
            .iter()
            .copied()
            .find(|root| *root != place.root() && root.source_unit() == place.root().source_unit())
            .expect("original separately formed key root");
        assert!(!path(wrong_root, &[*first, *second]));
        let [loan] = facts
            .loans()
            .iter()
            .filter(|loan| loan.call() == parent_source.call() && loan.argument() == operand)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one original exact shared Map receiver");
        };
        assert_eq!(loan.kind(), LoanKind::Shared);
        assert_eq!(loan.target(), parent.origin());
        let bindings = facts.borrow_results().bindings();
        assert_eq!(bindings.len(), if with_child { 2 } else { 1 });
        if with_child {
            let child = bindings
                .iter()
                .find(|binding| binding.binding() != parent.binding())
                .unwrap();
            assert_eq!(child.parent(), Some(parent.binding()));
            assert_eq!(child.origin(), parent.origin());
            assert!(child.source_loan().is_none());
        }

        // Ordinary Unit entry only; do not force a legacy family or route.
        let [main] = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|declaration| {
                declaration.name() == "main"
                    && declaration.kind() == SymbolKind::Function
                    && declaration.name_span().source_id() == user_id
                    && file.roots().contains(&declaration.root())
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authored root main")
        };
        let main_span = file.ast().items().get(main.root()).unwrap().span();
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
            lower_scalar_unit_with_entry(
                &sources,
                &inputs,
                &names,
                &types,
                &typed,
                &owned,
                main.id(),
            )
        });
        let (program, entry) = lowered.unwrap_or_else(|error| {
            panic!(
                "original nested Map field (child={with_child}): {error:?}; span={:?}",
                error.span.map(|span| sources.slice(span))
            )
        });
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert_eq!(function.origin, Origin::Source(main_span));
        assert!(
            routes.contains(&function.name),
            "actual main must use ordinary Refine: {routes:?}"
        );
        let instructions = &function.instructions;
        eprintln!(
            "nested Map child={with_child}: actual Refine {routes:?}; parent={parent:?}; fields={:?}; loans={:?}; SSA={instructions:#?}",
            place.fields(),
            facts.loans()
        );
        let [(lookup_at, lookup)] = instructions
            .iter()
            .enumerate()
            .filter(|(_, inst)| matches!(inst.operation, Operation::MapRequireValue { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual Map slot")
        };
        let Operation::MapRequireValue { source: map, .. } = lookup.operation else {
            unreachable!()
        };
        let [EntityId::Loan(parent_loan)] = lookup.results.as_slice() else {
            panic!("Map slot Shared loan")
        };
        // Trace each real loan backwards from the lookup, not some unrelated
        // projection with the same field index in this constructor program.
        let field_base = |loan| {
            let [(ordinal, inst)] = instructions
                .iter()
                .enumerate()
                .filter(|(_, inst)| inst.results.as_slice() == [EntityId::Loan(loan)])
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique actual projected loan definition")
            };
            let Operation::SharedHeapFieldLoan { base, field: 0 } = inst.operation else {
                panic!("exact single-field heap projection: {inst:?}")
            };
            (ordinal, base)
        };
        let (map_at, bucket) = field_base(map);
        let (bucket_at, table) = field_base(bucket);
        let [(table_at, root_begin)] = instructions
            .iter()
            .enumerate()
            .filter(|(_, inst)| inst.results.as_slice() == [EntityId::Loan(table)])
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual root loan")
        };
        let Operation::BorrowBegin {
            place: root_place,
            kind: SsaLoanKind::Shared,
        } = root_begin.operation
        else {
            panic!("root is borrowed, not moved: {root_begin:?}")
        };
        let [root] = instructions
            .iter()
            .filter(|inst| inst.results.as_slice() == [EntityId::Place(root_place)])
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual root place")
        };
        let Operation::RootPlace { owner } = root.operation else {
            panic!("actual owner place: {root:?}")
        };
        let end = |loan| {
            let [ordinal] = instructions
                .iter()
                .enumerate()
                .filter_map(|(i, inst)| {
                    matches!(inst.operation, Operation::BorrowEnd { loan: ended } if ended == loan)
                        .then_some(i)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual loan end {loan:?}")
            };
            ordinal
        };
        let [(consume, consumer)] = instructions
            .iter()
            .enumerate()
            .filter(|(_, inst)| {
                matches!(inst.operation, Operation::DirectCall { .. })
                    && sources.slice(inst.origin.span()) == Ok("consumeTable(table)")
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one original owner consumption")
        };
        let Operation::DirectCall { ref arguments, .. } = consumer.operation else {
            unreachable!()
        };
        let [EntityId::Value(consumed)] = arguments.as_slice() else {
            panic!("real owner operand")
        };
        let same_owner = *consumed == owner
            || instructions.iter().any(|inst| {
                matches!(inst.operation, Operation::RootPlaceTake { owner: original, place }
                if original == owner && place == root_place)
                    && inst.results.as_slice() == [EntityId::Value(*consumed)]
            });
        assert!(same_owner, "consume receives the same root owner");
        assert!(table_at < bucket_at && bucket_at < map_at && map_at < lookup_at);
        assert!(
            lookup_at < end(*parent_loan)
                && end(*parent_loan) < end(map)
                && end(map) < end(bucket)
                && end(bucket) < end(table)
                && end(table) < consume
        );
        let result = if with_child {
            let [(child_at, child)] = instructions.iter().enumerate().filter(|(_, inst)|
                matches!(inst.operation, Operation::SharedReborrow { source } if source == *parent_loan))
                .collect::<Vec<_>>()[..] else { panic!("one exact result child reborrow") };
            let [EntityId::Loan(child_loan)] = child.results.as_slice() else {
                panic!("actual child loan")
            };
            assert!(
                lookup_at < child_at
                    && child_at < end(*child_loan)
                    && end(*child_loan) < end(*parent_loan)
            );
            *child_loan
        } else {
            *parent_loan
        };
        let [print] = instructions
            .iter()
            .enumerate()
            .filter_map(|(i, inst)| {
                matches!(inst.operation, Operation::PrintString { value } if value == result)
                    .then_some(i)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual String observation")
        };
        assert!(lookup_at < print && print < end(result));
        crate::llvm::render_verified_program(&program).unwrap();
    }
}

#[test]
fn nested_projected_child_keeps_full_field_path_and_direct_consumer_boundary() {
    let mut source = CLI
        .split_once("const NESTED_FIELD_CHILD: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
        .to_owned();
    for (before, after) in [
        (
            "class Bucket(val values: MutableMap<String, String>)",
            "value class Packet(val text: String)\nclass Bucket(val values: MutableMap<String, Packet>)",
        ),
        (
            r#"mutableMapOf("key" to "left")"#,
            r#"mutableMapOf("key" to Packet("left"))"#,
        ),
        (
            "borrow val child = parent",
            "borrow val child = parent.text",
        ),
    ] {
        assert_eq!(source.matches(before).count(), 1);
        source = source.replacen(before, after, 1);
    }
    let mut sources = SourceMap::new();
    let (user_id, file) = parsed(&mut sources, "nested-projected-map.ko", &source);
    let (pair_id, pair) = parsed(&mut sources, "koven-std/koven/core/pair.ko", PAIR);
    let inputs = [
        SourceUnitInput::new("single", "nested-projected-map.ko", user_id, &file),
        SourceUnitInput::new("koven-std", "koven/core/pair.ko", pair_id, &pair),
    ];
    let (mut env, types) = standard_environments();
    env.authorize_pair_source(&sources, pair_id).unwrap();
    let (names, typed, owned) = analyze(&sources, &inputs, &env, &types);
    let facts = owned.ownership();
    let t = typed.types();
    let bindings = facts.borrow_results().bindings();
    let [parent] = bindings
        .iter()
        .filter(|binding| binding.source_loan().is_some())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual parent")
    };
    let [child] = bindings
        .iter()
        .filter(|binding| binding.parent() == Some(parent.binding()))
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual projected child")
    };
    let source_loan = parent.source_loan().unwrap();
    let UnitLoanTarget::Place(place) = parent.origin() else {
        panic!("actual stable source");
    };
    let Some([first, second]) = place.as_field_path() else {
        panic!("actual two-field origin");
    };
    assert_eq!(parent.origin(), child.origin());
    let formed = facts.formed_owned_locals();
    let path = |root, fields: &[UnitSymbolId]| {
        stable_owned_field_path(
            &file,
            &names,
            t,
            formed,
            source_loan.argument(),
            root,
            fields,
        )
    };
    assert!(path(place.root(), &[*first, *second]));
    assert!(!path(place.root(), &[*second, *first]));
    assert!(!path(place.root(), &[*second]));
    let wrong_root = formed
        .iter()
        .copied()
        .find(|root| *root != place.root() && root.source_unit() == place.root().source_unit())
        .unwrap();
    assert!(!path(wrong_root, &[*first, *second]));

    let [receiver_loan] = facts
        .loans()
        .iter()
        .filter(|loan| {
            loan.call() == source_loan.call() && loan.argument() == source_loan.argument()
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual Shared receiver");
    };
    let exact = |call, argument, target: &UnitLoanTarget| {
        receiver_loan.call() == call
            && receiver_loan.argument() == argument
            && receiver_loan.kind() == LoanKind::Shared
            && receiver_loan.target() == target
    };
    // The existing synchronous immediate-print helper must not inherit this
    // new lexical path. Actual projected child admission requires its unique
    // parent, unique loan and ordered lexical ends independently.
    assert!(!projected_string_parent(
        &file,
        &names,
        t,
        formed,
        parent,
        child.initializer(),
        exact,
    ));
    let indexes = ScopeIndexes::default();
    assert!(admitted_child(
        &file,
        &names,
        t,
        (facts, &indexes),
        child,
        parent.binding(),
        place,
    ));
    assert!(projected_string_parent_with_path(
        &file,
        &names,
        t,
        formed,
        (parent, child.initializer()),
        ProjectedMapPath::LexicalChild,
        exact,
    ));
    // A real same-function unrelated operand (the lookup key) cannot be
    // exchanged for the actual receiver lease.
    let [key_loan] = facts
        .loans()
        .iter()
        .filter(|loan| {
            loan.call() == source_loan.call() && loan.argument() != source_loan.argument()
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual independent key loan");
    };
    assert!(!projected_string_parent_with_path(
        &file,
        &names,
        t,
        formed,
        (parent, child.initializer()),
        ProjectedMapPath::LexicalChild,
        |call, argument, target| key_loan.call() == call
            && key_loan.argument() == argument
            && key_loan.kind() == LoanKind::Shared
            && key_loan.target() == target,
    ));
    assert!(!projected_string_parent_with_path(
        &file,
        &names,
        t,
        formed,
        (parent, source_loan.argument()),
        ProjectedMapPath::LexicalChild,
        exact,
    ));
}
