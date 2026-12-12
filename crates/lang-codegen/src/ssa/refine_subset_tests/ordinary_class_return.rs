//! A plain class live across an if: prove ordinary Refine and cleanup on both returns.
//! The class has no deinit and no resource field, so this is not lexical-resource transport.
use lang_frontend::name_resolution::SymbolKind;

use super::{
    observe_routing,
    routing::{routes_from_entry, routes_with_sibling},
};
use crate::{
    native_tests::boxed_enum_tests::{
        assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
    },
    ssa::{
        model::{Function, Operation, Program, TerminatorKind},
        verify::verify_program,
    },
};

const CHOOSE: &str = r#"
class Packet(val first: Int, val second: Int, val label: String)
fun choose(stop: Boolean): Int {
    val packet = Packet(7, 11, "plain")
    if (stop) { return packet.first }
    return packet.second
}
"#;

const ENTRY: &str = r#"
fun entry(): Unit {
    if (choose(true) == 7) { println("early") }
    if (choose(false) == 11) { println("normal") }
}
"#;

fn assert_ordinary_returns(program: &Program, routes: &[String]) {
    verify_program(program).expect("no use after drop, duplicate drop, or leaked owner");
    let choose: &Function = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.contains(".choose.d"))
        .expect("the selected ordinary choose function");
    assert!(routes.contains(&choose.name), "{routes:?}");
    // The one allocation must be live at the split. Each reachable path must
    // read the selected field before dropping its owner and returning.
    let mut pending = vec![(choose.blocks[0].id, false, false, false)];
    let mut returned = 0;
    let mut visits = 0;
    while let Some((block, mut allocated, mut read, mut dropped)) = pending.pop() {
        visits += 1;
        assert!(visits <= 32, "bounded branch-only fixture");
        let block = choose.block(block).expect("block");
        for id in &block.instructions {
            match choose.instruction(*id).expect("instruction").operation {
                Operation::HeapAllocate { .. } => {
                    assert!(!allocated && !read && !dropped);
                    allocated = true;
                }
                Operation::HeapFieldRead { field: 0 | 1, .. } => {
                    assert!(allocated && !read && !dropped);
                    read = true;
                }
                Operation::Drop { .. } => {
                    assert!(allocated && read && !dropped);
                    dropped = true;
                }
                _ => {}
            }
        }
        match &block.terminator.as_ref().expect("terminator").kind {
            TerminatorKind::Return { values } => {
                assert!(allocated && read && dropped);
                assert_eq!(values.len(), 1);
                returned += 1;
            }
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => {
                assert!(
                    allocated && !read && !dropped,
                    "live owner at the if: allocated={allocated} read={read} dropped={dropped}"
                );
                for edge in [when_true, when_false] {
                    pending.push((edge.target, allocated, read, dropped));
                }
            }
            TerminatorKind::Branch(edge) => {
                pending.push((edge.target, allocated, read, dropped));
            }
            other => panic!("unexpected terminal shape: {other:?}"),
        }
    }
    assert_eq!(returned, 2, "check both actual CFG histories");
}

#[test]
fn ordinary_class_early_return_refines_and_retires_the_owner_on_both_paths() {
    let file = format!("{CHOOSE}{ENTRY}");
    let (program, routes) = routes_from_entry(&file, "entry");
    assert_ordinary_returns(&program.expect("ordinary rooted single source"), &routes);

    let caller = format!("import q.choose\n{ENTRY}");
    let (program, routes) = routes_with_sibling(&caller, CHOOSE, false);
    assert_ordinary_returns(&program.expect("ordinary cross-file source set"), &routes);

    let unit = UnitSource::analyze("ordinary-class-return.ko", &file).unwrap();
    unit.assert_frontend_clean();
    let (lowered, routes) =
        observe_routing(|| unit.lower_entry(unit.declaration("entry", SymbolKind::Function)));
    let (program, entry) = lowered.expect("ordinary in-memory entry");
    assert_ordinary_returns(&program, &routes);
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    // The literal payload needs no allocation and the class has no deinit.
    let output = run_counted_allocations_in_order(&llvm, &[0, 1]);
    assert_success(&output, b"early\nnormal\n");
}
