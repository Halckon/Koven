//! Indexed fields coverage, using the parent module fixtures.
use super::*;

#[test]
fn indexed_copy_field_uses_checked_element_and_releases_owner_after_read() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations, unit_source::UnitSource,
        },
        ssa::{
            model::{LoanKind, Operation, PlaceAccess},
            refine::observe_routing,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{UnitDropPoint, UnitDropTarget},
    };

    let source = r#"
class Holder(val n: Int)
fun indexed(xsUnused: Int, own xs: List<Holder>, i: Int): Int {
    return xs[i].n
}
fun main(): Unit {
    if (indexed(0, listOf(Holder(17), Holder(41)), 1) == 41) {
        println("selected")
    }
}
"#;
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("indexed-copy-source.ko", source)
        } else {
            UnitSource::analyze("indexed-copy-source.ko", source)
        }
        .unwrap();
        unit.assert_frontend_clean();
        let drops = unit.ownership().drops();
        let [(member, owner)] = drops
            .iter()
            .filter_map(|drop| {
                let UnitDropPoint::AfterExpression(member) = drop.point() else {
                    return None;
                };
                let UnitDropTarget::Named(owner) = drop.target() else {
                    return None;
                };
                (unit.ownership().indexed_copy_field_owner(member) == Some(owner))
                    .then_some((member, owner))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual indexed member drop");
        };
        let node = unit
            .parsed()
            .ast()
            .expressions()
            .get(member.expression())
            .unwrap();
        assert_eq!(unit.sources().slice(node.span()), Ok("xs[i].n"));
        assert_eq!(
            drops
                .iter()
                .filter(|drop| drop.target() == UnitDropTarget::Named(owner))
                .count(),
            1
        );

        let main = unit.declaration("main", SymbolKind::Function);
        let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
        let (program, entry) = lowered.expect("ordinary source lowers");
        let f = program
            .module(entry.module())
            .unwrap()
            .functions
            .iter()
            .find(|func| func.name.contains(".indexed.d"))
            .unwrap();
        assert!(routes.contains(&f.name), "{routes:?}");
        let [block] = f.blocks.as_slice() else {
            panic!("the checked place has one ordinary SSA block");
        };
        let [
            EntityId::Loan(unused),
            EntityId::Value(expected_owner),
            EntityId::Loan(formal_index),
        ] = block.parameters.as_slice()
        else {
            panic!("expected Borrow Int, owned List, Borrow Int ABI");
        };
        assert_ne!(
            unused, formal_index,
            "the two Int formals are distinct loans"
        );
        let [index_read, place, begin, read, end, drop] = f.instructions.as_slice() else {
            panic!("exact normal indexed read chain: {:?}", f.instructions);
        };
        let Operation::ContainerElementPlace { owner, index } = place.operation else {
            panic!("checked element")
        };
        assert_eq!(
            index_read.operation,
            Operation::Read {
                source: PlaceAccess::Loan(*formal_index)
            },
        );
        let Origin::Source(index_read_span) = index_read.origin else {
            panic!("index read retains its sole source operand");
        };
        assert_eq!(unit.sources().slice(index_read_span), Ok("i"));
        assert_eq!(index_read.results, [EntityId::Value(index)]);
        assert_eq!(owner, EntityId::Value(*expected_owner));
        let Operation::BorrowBegin {
            place: borrowed_place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("actual shared loan")
        };
        let Operation::HeapFieldRead { receiver, field: 0 } = read.operation else {
            panic!("Copy field read")
        };
        assert_eq!(place.results, [EntityId::Place(borrowed_place)]);
        assert_eq!(begin.results, [EntityId::Loan(receiver)]);
        assert_eq!(end.operation, Operation::BorrowEnd { loan: receiver });
        let EntityId::Value(owner) = owner else {
            panic!("owned List ABI")
        };
        assert_eq!(drop.operation, Operation::Drop { owner });
        let [EntityId::Value(field_value)] = read.results.as_slice() else {
            panic!("one Copy field result");
        };
        let TerminatorKind::Return { values } = &block.terminator.as_ref().unwrap().kind else {
            panic!("return the actual read value");
        };
        assert_eq!(values, &[*field_value]);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations(&llvm, 3),
            b"selected
",
        );
    }

    // A computed index has no narrow receipt; the ordinary element field read (SPEC-1375)
    // copies the field and keeps the owner alive until after it.
    let computed = source
        .replace("xs[i].n", "xs[i - 1].n")
        .replace("1) == 41", "1) == 17");
    let unit = UnitSource::analyze("indexed-copy-computed.ko", &computed).unwrap();
    unit.assert_frontend_clean();
    let [(member, _)] = unit
        .ownership()
        .drops()
        .iter()
        .filter_map(|drop| match (drop.point(), drop.target()) {
            (UnitDropPoint::AfterExpression(member), UnitDropTarget::Named(owner)) => {
                Some((member, owner))
            }
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one computed member drop");
    };
    let node = unit.parsed().ast().expressions().get(member.expression());
    assert_eq!(
        unit.sources().slice(node.unwrap().span()),
        Ok("xs[i - 1].n")
    );
    assert_eq!(unit.ownership().indexed_copy_field_owner(member), None);
    let main = unit.declaration("main", SymbolKind::Function);
    let (program, entry) = unit
        .lower_entry(main)
        .expect("ordinary element read lowers");
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_success(&run_counted_allocations(&llvm, 3), b"selected\n");

    let invalid = source.replace("xs[i].n", "xs[false].n");
    let rejection = UnitSource::analyze("indexed-copy-bad-index.ko", &invalid)
        .err()
        .expect("Boolean index is invalid");
    assert!(
        rejection
            .report
            .diagnostics
            .iter()
            .any(|(stage, diagnostic)| {
                *stage == "types" && diagnostic.code().to_string() == "L0128"
            })
    );
}

#[test]
fn literal_index_reads_the_resolved_foreign_field_in_either_input_order() {
    use crate::{
        native_tests::boxed_enum_tests::{assert_success, run_counted_allocations},
        ssa::model::{LoanKind, ScalarConstant},
    };
    use lang_frontend::{ownership_checking::UnitDropPoint, type_checking::UnitExpressionId};
    let provider = "package q
class Holder(val padding: Int, val n: Int)";
    let consumer = r#"
package p
import q.Holder
fun indexed(own xs: List<Holder>): Int {
    return xs[1].n
}
fun entry(): Unit {
    if (indexed(listOf(Holder(101, 17), Holder(202, 41))) == 41) {
        println("selected")
    }
}
"#;
    for reverse in [false, true] {
        let mut sources = SourceMap::new();
        let (caller_id, caller) = parsed(&mut sources, "p/read.ko", consumer);
        let (holder_id, holders) = parsed(&mut sources, "q/holders.ko", provider);
        let mut inputs = [
            SourceUnitInput::new("root", "p/read.ko", caller_id, &caller),
            SourceUnitInput::new("root", "q/holders.ko", holder_id, &holders),
        ];
        if reverse {
            inputs.reverse();
        }
        let (name_environment, type_environment) = standard_environments();
        let (names, typed, owned) =
            analyze(&sources, &inputs, &name_environment, &type_environment);
        let source_unit = |id| {
            names
                .names()
                .source_units()
                .iter()
                .find(|unit| unit.resolution().source_id() == id)
                .unwrap()
                .source_unit()
        };
        let caller_unit = source_unit(caller_id);
        let holder_unit = source_unit(holder_id);
        assert_ne!(caller_unit, holder_unit);
        let [(local, _)] = caller
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| sources.slice(node.span()) == Ok("xs[1].n"))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one literal indexed field in the actual caller AST");
        };
        let member = UnitExpressionId::new(caller_unit, local);
        let projection = typed.types().aggregate_projection(member).unwrap();
        assert_eq!(projection.field().source_unit(), holder_unit);
        let owner = owned.ownership().indexed_copy_field_owner(member).unwrap();
        assert_eq!(owner.source_unit(), caller_unit);
        assert_eq!(
            owned
                .ownership()
                .drops()
                .iter()
                .filter(|drop| {
                    drop.point() == UnitDropPoint::AfterExpression(member)
                        && drop.target()
                            == lang_frontend::ownership_checking::UnitDropTarget::Named(owner)
                })
                .count(),
            1,
        );
        let entry = declaration(&names, "p", "entry");
        let (result, routes) = observe_routing(|| {
            lower_scalar_unit_with_entry(
                &sources,
                &inputs,
                &names,
                &type_environment,
                &typed,
                &owned,
                entry,
            )
        });
        let (program, entry) = result.expect("foreign field read lowers");
        let function = program
            .module(entry.module())
            .unwrap()
            .functions
            .iter()
            .find(|f| f.name.starts_with("koven.p.indexed.d"))
            .unwrap();
        assert!(routes.contains(&function.name), "{routes:?}");
        let [index, address, begin, read, end, drop] = function.instructions.as_slice() else {
            panic!(
                "one actual literal checked index and cleanup: {:?}",
                function.instructions
            );
        };
        assert_eq!(
            index.operation,
            Operation::Constant(ScalarConstant::Integer(1))
        );
        let Operation::ContainerElementPlace {
            owner: EntityId::Value(owner),
            index: used,
        } = address.operation
        else {
            panic!("checked owned list address");
        };
        assert_eq!(index.results, [EntityId::Value(used)]);
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            panic!("borrow actual selected element");
        };
        assert_eq!(address.results, [EntityId::Place(place)]);
        let Operation::HeapFieldRead { receiver, field: 1 } = read.operation else {
            panic!("use foreign Holder.n, not the field at physical offset zero");
        };
        assert_eq!(begin.results, [EntityId::Loan(receiver)]);
        assert_eq!(end.operation, Operation::BorrowEnd { loan: receiver });
        assert_eq!(drop.operation, Operation::Drop { owner });
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        assert_success(
            &run_counted_allocations(&llvm, 3),
            b"selected
",
        );
    }
}
