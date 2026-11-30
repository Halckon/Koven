//! Work counts at ordinary nullable When refinement, not wall-clock timings.
use std::{cell::Cell, fmt::Write};

type NullableWhenWork = (usize, usize, usize, usize, usize);

thread_local! {
    static COUNTS: Cell<Option<NullableWhenWork>> = const { Cell::new(None) };
}

pub(super) fn visit(update: impl FnOnce(&mut NullableWhenWork)) {
    COUNTS.with(|counts| {
        if let Some(mut value) = counts.get() {
            update(&mut value);
            counts.set(Some(value));
        }
    });
}

fn measure(work: impl FnOnce()) -> NullableWhenWork {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTS.with(|counts| counts.set(None));
        }
    }
    COUNTS.with(|counts| assert!(counts.replace(Some((0, 0, 0, 0, 0))).is_none()));
    let _reset = Reset;
    work();
    COUNTS.with(|counts| counts.take().unwrap())
}

#[test]
fn nullable_subject_witnesses_are_indexed_once_for_real_refine_callers() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{model::Operation, refine::observe_routing},
    };
    use lang_frontend::name_resolution::SymbolKind;

    for callers in [8, 16] {
        let mut source = String::from("class Node {}\nfun see(node: Node): Unit {}\n");
        for index in 0..callers {
            writeln!(source, "fun clear{index}(own input: Node?): Unit {{ var x = input\nwhen (x) {{ null -> {{}}\nelse -> {{ x = null\n if (x != null) {{ see(x) }} }} }} }}").unwrap();
        }
        source += "fun entry(): Unit {\n";
        for index in 0..callers {
            writeln!(source, "clear{index}(null)").unwrap();
        }
        source += "}";
        let unit = UnitSource::analyze("nullable-witness-index.ko", &source).unwrap();
        unit.assert_frontend_clean();
        assert_eq!(unit.types().nullable_when_uses().len(), callers);
        let counts = measure(|| {
            let (result, routes) = observe_routing(|| {
                unit.lower_entry(unit.declaration("entry", SymbolKind::Function))
            });
            let (program, entry) = result.unwrap();
            for caller in program.modules[0]
                .functions
                .iter()
                .filter(|f| f.name.contains(".clear"))
            {
                assert!(routes.contains(&caller.name), "{routes:?}");
                assert_eq!(
                    caller
                        .instructions
                        .iter()
                        .filter(|i| matches!(i.operation, Operation::NullableIsNull { .. }))
                        .count(),
                    1,
                    "one genuine tag test"
                );
            }
            assert_eq!(
                routes.iter().filter(|name| name.contains(".clear")).count(),
                callers
            );
            crate::ssa::verify::verify_program(&program).unwrap();
            crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        });
        assert_eq!(
            (counts.0, counts.1, counts.2),
            (callers, 3 * callers, 3 * callers)
        );
        assert_eq!(
            counts.3, callers,
            "typed descriptors index once for the Unit"
        );
        assert!(
            counts.4 >= 4 * callers,
            "subset and emission both query the index"
        );
    }
}

#[test]
fn control_rows_preserve_duplicates_and_do_not_mix_sibling_controls() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    let unit = UnitSource::analyze(
        "nullable-witness-order.ko",
        r#"
class Node {}
fun first(own input: Node?): Unit { var x = input
when (x) { null -> {}
else -> { x = null } } }
fun second(own input: Node?): Unit { var x = input
when (x) { null -> {}
else -> { x = null } } }
"#,
    )
    .unwrap();
    let [a, b] = unit.types().nullable_when_uses() else {
        panic!("two original typed witnesses")
    };
    assert_ne!(a.control(), b.control());
    let facts = [*a, *b, *a];
    let index = super::RefineDropIndex::default();
    assert_eq!(index.nullable_when_use_rows(&facts, a.control()), [0, 2]);
    assert_eq!(index.nullable_when_use_rows(&facts, b.control()), [1]);
    assert!(
        index
            .nullable_when_use_rows(&facts, a.expression())
            .is_empty()
    );
    let [left, right] = unit.types().nullable_whens() else {
        panic!("two original typed descriptors");
    };
    let descriptors = [left.clone(), right.clone(), left.clone()];
    assert!(std::ptr::eq(
        index
            .nullable_when_descriptor(&descriptors, left.expression())
            .unwrap(),
        &descriptors[0]
    ));
    assert!(std::ptr::eq(
        index
            .nullable_when_descriptor(&descriptors, right.expression())
            .unwrap(),
        &descriptors[1]
    ));
    assert!(
        index
            .nullable_when_descriptor(&descriptors, a.expression())
            .is_none()
    );
}

#[test]
fn owned_string_presence_probes_without_reading_sibling_witnesses() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{model::Operation, refine::observe_routing},
    };
    use lang_frontend::name_resolution::SymbolKind;

    for callers in [8, 16] {
        let mut source = String::from("class Node {}\nfun see(node: Node): Unit {}\n");
        for index in 0..callers {
            writeln!(source, "fun clear{index}(own input: Node?): Unit {{ var x = input\nwhen (x) {{ null -> {{}}\nelse -> {{ x = null\n if (x != null) {{ see(x) }} }} }} }}").unwrap();
            writeln!(source, "fun tag{index}(own text: String?): Unit {{ when (text) {{ null -> println(\"null\")\nelse -> println(\"present\") }} }}").unwrap();
        }
        source += "fun entry(): Unit {\n";
        for index in 0..callers {
            writeln!(source, "clear{index}(null)\ntag{index}(null)").unwrap();
        }
        source += "}";
        let unit = UnitSource::analyze("owned-string-presence-work.ko", &source).unwrap();
        unit.assert_frontend_clean();
        assert_eq!(
            unit.types().nullable_when_uses().len(),
            callers,
            "only the sibling clears publish typed use rows"
        );
        let counts = measure(|| {
            let (result, routes) = observe_routing(|| {
                unit.lower_entry(unit.declaration("entry", SymbolKind::Function))
            });
            let (program, entry) = result.unwrap();
            let tags = program.modules[0]
                .functions
                .iter()
                .filter(|f| f.name.contains(".tag"));
            assert_eq!(tags.clone().count(), callers);
            for tag in tags {
                assert!(routes.contains(&tag.name), "{routes:?}");
                assert_eq!(
                    tag.instructions
                        .iter()
                        .filter(|i| matches!(i.operation, Operation::NullableIsNull { .. }))
                        .count(),
                    1
                );
            }
            crate::ssa::verify::verify_program(&program).unwrap();
            crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        });
        assert_eq!(
            (counts.0, counts.1, counts.2),
            (callers, 6 * callers, 3 * callers),
            "each String subject adds two empty probes (subset and emission), no sibling row visits"
        );
    }
}

thread_local! {
    static DROP_PROOF_WORK: Cell<Option<(usize, usize, usize)>> = const { Cell::new(None) };
}

pub(super) fn visit_drop_proof(update: impl FnOnce(&mut (usize, usize, usize))) {
    DROP_PROOF_WORK.with(|counts| {
        if let Some(mut value) = counts.get() {
            update(&mut value);
            counts.set(Some(value));
        }
    });
}

#[test]
fn owned_replacement_drop_proofs_only_visit_exact_point_rows() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{model::Operation, refine::observe_routing},
    };
    use lang_frontend::name_resolution::SymbolKind;

    for callers in [8, 16] {
        let mut source = String::from("class Node {}\n");
        for index in 0..callers {
            writeln!(
                source,
                "fun unrelated{index}(own dropped: Node?): Unit {{}}"
            )
            .unwrap();
            writeln!(source, "fun replace{index}(own input: Node?, own replacement: Node?): Unit {{ var x = input\nwhen (x) {{ null -> {{}}\nelse -> {{ x = replacement }} }} }}").unwrap();
        }
        source += "fun entry(): Unit {\n";
        for index in 0..callers {
            writeln!(source, "unrelated{index}(null)\nreplace{index}(null, null)").unwrap();
        }
        source += "}";
        let unit = UnitSource::analyze("nullable-replacement-drop-work.ko", &source).unwrap();
        unit.assert_frontend_clean();
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                DROP_PROOF_WORK.with(|counts| counts.set(None));
            }
        }
        DROP_PROOF_WORK.with(|counts| assert!(counts.replace(Some((0, 0, 0))).is_none()));
        let _reset = Reset;
        let (result, routes) =
            observe_routing(|| unit.lower_entry(unit.declaration("entry", SymbolKind::Function)));
        let (program, entry) = result.unwrap();
        let replacements = program.modules[0]
            .functions
            .iter()
            .filter(|f| f.name.contains(".replace"));
        assert_eq!(replacements.clone().count(), callers);
        for function in replacements {
            assert!(routes.contains(&function.name), "{routes:?}");
            assert_eq!(
                function
                    .instructions
                    .iter()
                    .filter(|i| matches!(i.operation, Operation::NullableIsNull { .. }))
                    .count(),
                1
            );
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();

        let counts = DROP_PROOF_WORK.with(|counts| counts.take().unwrap());
        assert_eq!(
            counts,
            (2 * callers, 2 * callers, 0),
            "subset and emission each visit one subject row, never an unrelated drop"
        );
    }
}

#[test]
fn temporary_subject_drop_proofs_only_visit_exact_point_rows() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{model::TerminatorKind, refine::observe_routing},
    };
    use lang_frontend::name_resolution::SymbolKind;

    for callers in [8, 16] {
        let mut source = String::from(
            "class Node {}\nfun make(own present: Boolean): Node? { if (present) { val result: Node? = Node(); return result }; return null }\n",
        );
        for index in 0..callers {
            writeln!(
                source,
                "fun unrelated{index}(own dropped: Node?): Unit {{}}"
            )
            .unwrap();
            writeln!(source, "fun temporary{index}(own present: Boolean): Unit {{ when (((make(present)))) {{ null -> println(\"null\"); else -> println(\"present\") }} }}").unwrap();
        }
        source += "fun entry(): Unit {\n";
        for index in 0..callers {
            writeln!(source, "unrelated{index}(null)\ntemporary{index}(true)").unwrap();
        }
        source += "}";
        let unit = UnitSource::analyze("temporary-when-drop-work.ko", &source).unwrap();
        unit.assert_frontend_clean();
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                DROP_PROOF_WORK.with(|counts| counts.set(None));
            }
        }
        DROP_PROOF_WORK.with(|counts| assert!(counts.replace(Some((0, 0, 0))).is_none()));
        let _reset = Reset;
        let (result, routes) =
            observe_routing(|| unit.lower_entry(unit.declaration("entry", SymbolKind::Function)));
        let (program, entry) = result.unwrap();
        let temporaries = program.modules[0]
            .functions
            .iter()
            .filter(|f| f.name.contains(".temporary"));
        assert_eq!(temporaries.clone().count(), callers);
        for function in temporaries {
            assert!(routes.contains(&function.name), "{routes:?}");
            assert!(function.blocks.iter().any(|block| matches!(
                block.terminator.as_ref().map(|term| &term.kind),
                Some(TerminatorKind::NullableBranch { .. })
            )));
        }
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_eq!(
            DROP_PROOF_WORK.with(|counts| counts.take().unwrap()),
            (4 * callers, 4 * callers, 0)
        );
    }
}

#[test]
fn temporary_drop_proof_preserves_cross_operand_rejection_and_cleanup_multiplicity() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};

    let unit = UnitSource::analyze(
        "temporary-when-drop-contract.ko",
        r#"
class Node {}
fun inspect(own input: Node?): Node? = input
fun entry(own input: Node?): Unit {
    when (((inspect(input)))) { null -> println("null"); else -> println("present") }
}
"#,
    )
    .unwrap();
    let [descriptor] = unit.types().nullable_whens() else {
        panic!("one descriptor")
    };
    let control = descriptor.expression();
    let subject = descriptor.subject();
    assert_ne!(control, subject);
    let drop = *unit
        .ownership()
        .drops()
        .iter()
        .find(|fact| {
            fact.point() == UnitDropPoint::AfterExpression(control)
                && fact.target() == UnitDropTarget::Temporary(subject)
        })
        .expect("one published normal-position subject cleanup");
    let prove = |facts: &[_], operands: &[_], expected| {
        let index = super::RefineDropIndex::default();
        let indexed = super::temporary_when_drop_contract(
            Some(&index),
            facts,
            operands,
            control,
            subject,
            expected,
        );
        assert_eq!(
            indexed,
            super::temporary_when_drop_contract(None, facts, operands, control, subject, expected)
        );
        indexed
    };
    assert!(prove(&[drop], &[subject], 1));
    assert!(prove(&[], &[subject], 0));
    assert!(!prove(&[drop], &[subject], 0));
    assert!(
        !prove(&[drop, drop], &[subject], 1),
        "duplicate finish rows are rejected"
    );
    // The unchanged real drop is cross-matched as an early retirement under
    // a hypothetical grouping list containing both distinct IDs.
    assert!(
        !prove(&[drop], &[control, subject], 1),
        "different point/target operands still match"
    );
}
