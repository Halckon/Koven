//! Reference ABI and bodies for closed range custody callees.
use super::{SourceMap, SourceUnitInput, standard_environments};

const CLOSED_LEAVES: &str =
    "fun id(xs:List<Int>):borrow List<Int> from xs=xs\nfun read(v:View<Int>):Unit{}\n";

#[test]
fn ordinary_lowering_proves_the_closed_leaf_reference_bodies() {
    use crate::ssa::{
        model::{
            EntityId, EntityType, LoanKind, SequentialContainerKind, SsaTypeKind, TerminatorKind,
        },
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
        verify::verify_program,
    };
    // This exercises these declarations through ordinary lowering; it does
    // not prove that a composed DirectRange caller is admitted.
    let mut sources = SourceMap::new();
    let text = format!("package p\n{CLOSED_LEAVES}");
    let (id, file) = parsed(&mut sources, "p/leaves.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/leaves.ko", id, &file)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    for name in ["id", "read"] {
        let (program, entry) = lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "p", name),
        )
        .expect("ordinary Unit can lower this concrete leaf");
        verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let leaf = module.function(entry).unwrap();
        let [block] = leaf.blocks.as_slice() else {
            panic!("one direct entry")
        };
        let [EntityId::Loan(formal)] = block.parameters.as_slice() else {
            panic!("one concrete shared parameter");
        };
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        } = leaf.entity(EntityId::Loan(*formal)).unwrap().ty
        else {
            panic!("shared loan")
        };
        let list = if name == "id" {
            assert_eq!(leaf.borrow_return, Some(0));
            assert_eq!(leaf.return_types.as_slice(), &[target]);
            assert_eq!(
                block.terminator.as_ref().unwrap().kind,
                TerminatorKind::BorrowReturn { loan: *formal }
            );
            target
        } else {
            assert!(leaf.borrow_return.is_none() && leaf.return_types.is_empty());
            assert_eq!(
                block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Return { values: vec![] }
            );
            let SsaTypeKind::RangeView { source } = module.types[target.index()] else {
                panic!("View metadata")
            };
            source
        };
        assert!(matches!(
            module.types[list.index()],
            SsaTypeKind::SequentialContainer {
                kind: SequentialContainerKind::List,
                ..
            }
        ));
        assert!(
            block.instructions.is_empty(),
            "no extra owner or loan in a closed leaf body"
        );
    }
}

#[test]
fn ordinary_list_borrow_handoff_releases_before_moving_the_same_owner() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::model::{EntityId, Operation},
    };
    use lang_frontend::name_resolution::SymbolKind;

    let source = "fun id(xs: List<Int>): borrow List<Int> from xs = xs\n        fun observe(xs: List<Int>): Unit { if (xs.size == 2) { println(\"borrowed\") } }\n        fun consume(own xs: List<Int>): Unit { if (xs.size == 2) { println(\"moved\") } }\n        fun entry(): Unit { val xs = listOf(7, 9); observe(id(xs)); consume(xs) }";
    let unit = UnitSource::analyze("list-borrow-handoff.ko", source).unwrap();
    unit.assert_frontend_clean();
    let [handoff] = unit.ownership().borrow_results().call_uses() else {
        panic!("one synchronous handoff in the original Unit");
    };
    assert!(unit.ownership().borrow_results().range_uses().is_empty());
    assert_eq!(
        handoff.end_point(),
        lang_frontend::ownership_checking::UnitDropPoint::CallReturn(handoff.call())
    );

    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let entry_body = module.function(entry).unwrap();
    let [owner] = entry_body
        .instructions
        .iter()
        .find_map(|inst| {
            matches!(inst.operation, Operation::ContainerConstruct { .. })
                .then_some(inst.results.as_slice())
        })
        .unwrap()
    else {
        panic!("one concrete backing owner");
    };
    let (source, returned, producer) = entry_body
        .instructions
        .iter()
        .find_map(|inst| {
            if let (Operation::BorrowCall { source, .. }, [EntityId::Loan(returned)]) =
                (&inst.operation, inst.results.as_slice())
            {
                Some((*source, *returned, inst.id.index()))
            } else {
                None
            }
        })
        .unwrap();
    assert_ne!(source, returned);
    let call = |name: &str, operand: EntityId| {
        entry_body
            .instructions
            .iter()
            .find_map(|inst| match &inst.operation {
                Operation::DirectCall {
                    callee, arguments, ..
                } if module.function(*callee).unwrap().name.contains(name)
                    && arguments == &[operand] =>
                {
                    Some(inst.id.index())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("{name} must receive {operand:?}"))
    };
    let end = |loan| {
        entry_body
            .instructions
            .iter()
            .find_map(|inst| {
                (inst.operation == Operation::BorrowEnd { loan }).then_some(inst.id.index())
            })
            .unwrap()
    };
    let observe = call("observe", EntityId::Loan(returned));
    let consume = call("consume", *owner);
    assert!(
        producer < observe
            && observe < end(returned)
            && end(returned) < end(source)
            && end(source) < consume
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[0]);
    assert_success(&output, b"borrowed\nmoved\n");
}

#[test]
fn ordinary_list_borrow_handoff_does_not_cross_unproved_returning_argument() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};

    let source = "fun id(xs: List<Int>): borrow List<Int> from xs = xs
        fun observe(xs: List<Int>, n: Int): Unit {
            if (xs.size == 2 && n == 1) { println(\"borrowed\") }
        }
        fun consume(own xs: List<Int>): Unit {
            if (xs.size == 2) { println(\"moved\") }
        }
        fun run(stop: Boolean): Unit {
            val xs = listOf(7, 9)
            observe(id(xs), if (stop) { return } else 1)
            consume(xs)
        }
        fun entry(): Unit { run(true); run(false) }";
    // The straight-line handoff has no proof for cleanup while a later
    // argument returns. Reject the original inner borrow before SSA.
    let rejected = UnitSource::analyze("list-borrow-early-argument.ko", source)
        .err()
        .expect("an unproved abandonment must not acquire an executable capability");
    assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
    assert_eq!(
        rejected.report.stages,
        [("parse", 0), ("names", 0), ("types", 0), ("ownership", 1)]
    );
    let [(stage, diagnostic)] = rejected.report.diagnostics.as_slice() else {
        panic!("one ownership boundary diagnostic: {:?}", rejected.report);
    };
    assert_eq!(*stage, "ownership");
    assert_eq!(diagnostic.code().to_string(), "L0164");
    assert_eq!(
        rejected.sources.slice(diagnostic.primary_span()),
        Ok("id(xs)")
    );
    assert_eq!(
        diagnostic.primary_span().start(),
        source.rfind("id(xs)").unwrap()
    );
}
