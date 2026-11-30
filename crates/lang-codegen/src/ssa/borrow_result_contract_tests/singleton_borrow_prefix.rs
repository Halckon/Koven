use super::*;
use crate::ssa::{unit_lower::lower_owned_unit_with_entry, unit_lower_test_support::parsed};
use lang_frontend::{
    name_resolution::{
        UnitReferenceTarget, index_compilation_unit, resolve_compilation_unit_names,
    },
    ownership_checking::{
        UnitValueDeliveryKind, check_compilation_unit_ownership, owned_compilation_unit_view,
    },
    parser::Expression,
    type_checking::{
        UnitExpressionId, check_compilation_unit_types, complete_compilation_unit_types,
    },
};

const SOURCE: &str = r#"
class Leaf { deinit() { println("drop-leaf") } }
fun make(): Rc<Leaf> { println("make"); return Rc(Leaf()) }
fun id(input: List<Int>): borrow List<Int> from input = input
object Gate {
    fun inspect(held: Rc<Leaf>, items: List<Int>, stop: Int): Unit { println("dispatch") }
}
fun consume(own values: List<Int>): Unit { if (values.size == 2) { println("moved") } }
fun run(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    Gate.inspect(make(), id(xs), if (stop) { return } else 0)
    consume(xs)
}
fun entry(): Unit { run(true); println("early done"); run(false); println("normal done") }
"#;

#[test]
fn ordinary_singleton_borrow_prefix_retires_temporary_and_list_on_exact_paths() {
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, source_ast) = parsed(&mut sources, "checked-mixed.ko", SOURCE);
        let inputs = [if rooted {
            SourceUnitInput::new("mixed-prefix", "checked-mixed.ko", source, &source_ast)
        } else {
            SourceUnitInput::memory_document(source, &source_ast)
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
            let [(id, _)] = source_ast
                .ast()
                .expressions()
                .iter()
                .filter(|(_, e)| sources.slice(e.span()).ok() == Some(needle))
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique real expression {needle}")
            };
            UnitExpressionId::new(unit, id)
        };
        let selected = [
            locate("Gate.inspect(make(), id(xs), if (stop) { return } else 0)"),
            locate("make()"),
            locate("id(xs)"),
            locate("if (stop) { return } else 0"),
            locate("return"),
        ];
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let Expression::Call { arguments, .. } = source_ast
            .ast()
            .expressions()
            .get(selected[2].expression())
            .unwrap()
            .payload()
        else {
            panic!("actual List provider")
        };
        let owner_use = source_ast
            .ast()
            .expressions()
            .get(arguments[0].value)
            .unwrap()
            .span();
        let UnitReferenceTarget::Symbol(owner) = *names
            .names()
            .references()
            .iter()
            .find(|r| r.source_unit() == unit && r.span() == owner_use)
            .unwrap()
            .target()
        else {
            panic!("actual owner reference")
        };
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw).unwrap();
        let typed = raw.validate().unwrap();
        let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
            .unwrap()
            .validate()
            .unwrap_or_else(|error| {
                panic!("ordinary strict validation rooted={rooted}: {error:?}")
            });
        let facts = owned.ownership();
        let receiver_fact = facts
            .receiver_fact(selected[0])
            .expect("actual singleton receiver");
        let [early] = facts.return_borrow_retirements_at(selected[2]) else {
            panic!("sealed List projection")
        };
        assert_eq!(early.exit(), selected[4]);
        assert!(early.member_receiver().is_none(), "not a borrowed Reader");
        assert!(facts.value_deliveries().iter().any(|row| {
            row.call() == locate("consume(xs)")
                && row.kind() == UnitValueDeliveryKind::Move
                && row
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == owner)
        }));
        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned).unwrap();
        let entry = index
            .declarations()
            .iter()
            .find(|d| d.source_unit() == unit && d.name() == "entry")
            .unwrap()
            .id();
        let (program, entry) = lower_owned_unit_with_entry(&view, entry)
            .unwrap_or_else(|error| panic!("actual ordinary lowering, rooted={rooted}: {error:?}"));
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let run = module
            .functions
            .iter()
            .find(|f| f.name.contains("run"))
            .unwrap();
        let callee_name = |id| module.function(id).unwrap().name.as_str();
        let (provider, child) = run
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowCall { callee, source, .. }, [EntityId::Loan(child)])
                    if callee_name(*callee).contains("id") =>
                {
                    Some((EntityId::Loan(*source), EntityId::Loan(*child)))
                }
                _ => None,
            })
            .unwrap();
        let rc_owner = run
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::DirectCall { callee, .. }, [owner @ EntityId::Value(_)])
                    if callee_name(*callee).contains("make") =>
                {
                    Some(*owner)
                }
                _ => None,
            })
            .unwrap();
        let placed = |loan_entity| {
            let place = run
                .instructions
                .iter()
                .find_map(|inst| match inst.operation {
                    Operation::BorrowBegin { place, .. } if inst.results == [loan_entity] => {
                        Some(place)
                    }
                    _ => None,
                })
                .unwrap();
            run.instructions
                .iter()
                .find_map(|inst| match inst.operation {
                    Operation::RootPlace { owner } if inst.results == [EntityId::Place(place)] => {
                        Some(EntityId::Value(owner))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let list_owner = placed(provider);
        let rc_loan = run
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowBegin { place, .. }, [loan @ EntityId::Loan(_)])
                    if run.instructions.iter().any(|root| {
                        matches!(root.operation,
                        Operation::RootPlace { owner } if EntityId::Value(owner) == rc_owner)
                            && root.results == [EntityId::Place(*place)]
                    }) =>
                {
                    Some(*loan)
                }
                _ => None,
            })
            .unwrap();
        let receiver = run
            .instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (Operation::BorrowBegin { .. }, [loan @ EntityId::Loan(_)])
                    if inst.origin.span() == receiver_fact.begin_span() =>
                {
                    Some(*loan)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("actual singleton receiver slot {rooted}: {run:?}"));
        assert_ne!(receiver, rc_loan);
        assert_ne!(receiver, provider);
        let TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } = &run.blocks[0].terminator.as_ref().unwrap().kind
        else {
            panic!("real split")
        };
        for (mut edge, normal) in [(when_true, false), (when_false, true)] {
            let mut entities = [child, provider, rc_loan, receiver, rc_owner, list_owner];
            let mut events = Vec::new();
            let mut returned = false;
            for _ in &run.blocks {
                let block = run.block(edge.target).unwrap();
                for entity in &mut entities {
                    let previous = *entity;
                    let mut forms =
                        edge.arguments.iter().zip(&block.parameters).filter_map(
                            |(actual, formal)| (*actual == previous).then_some(*formal),
                        );
                    if let Some(formal) = forms.next() {
                        *entity = formal;
                    }
                    assert!(forms.next().is_none());
                }
                for id in &block.instructions {
                    match &run.instruction(*id).unwrap().operation {
                        Operation::BorrowEnd { loan } => {
                            if let Some(pos) = entities[..4]
                                .iter()
                                .position(|x| *x == EntityId::Loan(*loan))
                            {
                                events.push(pos);
                            }
                        }
                        Operation::Drop { owner } => {
                            if let Some(pos) = entities[4..]
                                .iter()
                                .position(|x| *x == EntityId::Value(*owner))
                            {
                                events.push(pos + 4);
                            }
                        }
                        Operation::DirectCall {
                            callee,
                            receiver,
                            arguments,
                        } => {
                            let name = callee_name(*callee);
                            if name.contains("inspect") {
                                assert_eq!(*receiver, Some(entities[3]));
                                assert_eq!(arguments[..2], [entities[2], entities[0]]);
                                events.push(6);
                            } else if name.contains("consume") {
                                assert_eq!(arguments.as_slice(), &[entities[5]]);
                                events.push(7);
                            }
                        }
                        _ => {}
                    }
                }
                match &block.terminator.as_ref().unwrap().kind {
                    TerminatorKind::Branch(next) => edge = next,
                    TerminatorKind::Return { .. } => {
                        returned = true;
                        break;
                    }
                    _ => panic!("unexpected control in bounded mixed prefix"),
                }
            }
            assert!(returned);
            if normal {
                assert_eq!(
                    events,
                    [6, 0, 1, 2, 3, 4, 7],
                    "actual dispatch, four ends, Rc drop and original List move"
                );
            } else {
                assert_eq!(
                    events,
                    [0, 1, 2, 3, 4, 5],
                    "actual ends then two drops, no dispatch or move"
                );
            }
        }
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if rooted {
            use crate::native_tests::boxed_enum_tests::{assert_success, run_counted_allocations};
            // Each path owns one List allocation and one Leaf + Rc allocation pair.
            // The runner rejects missing or duplicate frees of any allocation.
            assert_success(
                &run_counted_allocations(&llvm, 6),
                b"make\ndrop-leaf\nearly done\nmake\ndispatch\ndrop-leaf\nmoved\nnormal done\n",
            );
        }
    }
}

#[test]
fn ordinary_singleton_borrow_prefix_rejects_unproved_variants() {
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;
    for source in [
        SOURCE.replace("val xs =", "var xs ="),
        SOURCE.replace("{ return } else 0", "{ println(\"extra\"); return } else 0"),
    ] {
        let err = UnitSource::analyze("singleton-borrow-prefix-refused.ko", &source)
            .err()
            .expect("a different local or control body must not acquire mixed authority");
        assert!(
            err.report
                .diagnostics
                .iter()
                .any(|(stage, d)| *stage == "ownership" && d.code().to_string() == "L0164"),
            "{err:?}"
        );
    }
}
