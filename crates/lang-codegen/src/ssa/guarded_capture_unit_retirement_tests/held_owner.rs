//! Carry the actual owner while its callable survives a sequential for exit.
use super::{EntityId, Operation, SymbolKind, UnitSource};
use crate::native_tests::boxed_enum_tests::{
    assert_success, lower_to_llvm, run_counted_allocations_in_order,
};
use lang_frontend::ownership_checking::{UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget};

const SOURCE: &str =
    "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, flags: List<Boolean>) {
            var f: () -> Unit = { read(xs) }
            for (_ in flags) { break }
            val used = f()
        }";

#[test]
fn named_source_of_surviving_closure_drops_only_after_the_post_loop_call() {
    for body in [
        "for (_ in flags) { break }",
        "for (stop in flags) { if (stop) { break } }",
        "for (_ in flags) { val inside = f(); break }",
    ] {
        let source = SOURCE.replace("for (_ in flags) { break }", body);
        let unit = UnitSource::analyze("held-owner-break.ko", &source).unwrap();
        unit.assert_frontend_clean();
        let [capture] = unit.ownership().captures() else {
            panic!("one shared capture");
        };
        let UnitClosureCaptureSource::Symbol(root) = capture.source() else {
            panic!("actual captured owner identity");
        };
        let point = unit
            .ownership()
            .drops()
            .iter()
            .filter(|fact| fact.target() == UnitDropTarget::Named(root))
            .map(|fact| fact.point())
            .collect::<Vec<_>>();
        let [UnitDropPoint::CallReturn(call)] = point.as_slice() else {
            panic!("no drop on either loop exit; one drop after the use: {point:?}");
        };
        let syntax = unit
            .parsed()
            .ast()
            .expressions()
            .get(call.expression())
            .unwrap()
            .span();
        assert_eq!(syntax.start(), source.rfind("f()").unwrap());
        let (program, entry) = unit
            .lower_entry(unit.declaration("run", SymbolKind::Function))
            .unwrap();
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        let function = program
            .module(entry.module())
            .unwrap()
            .function(entry)
            .unwrap();
        let suffix = function
            .instructions
            .iter()
            .find(|inst| {
                inst.origin.span().start() == syntax.start()
                    && matches!(inst.operation, Operation::CallableInvoke { .. })
            })
            .unwrap();
        let Operation::CallableInvoke { callable, .. } = suffix.operation else {
            unreachable!()
        };
        let tail = function
            .instructions
            .iter()
            .filter(|inst| inst.block == suffix.block && inst.id.index() > suffix.id.index())
            .filter_map(|inst| {
                if let Operation::Drop { owner } = inst.operation {
                    Some(EntityId::Value(owner))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let [environment, owner] = tail.as_slice() else {
            panic!("release closure before captured owner: {tail:?}");
        };
        assert_eq!(*environment, EntityId::Value(callable));
        assert_ne!(environment, owner);

        let visible = source.replace(
            "fun read(xs: List<Int>) {}",
            "fun read(xs: List<Int>) { if (xs[0] == 7) { println(\"source\") } }",
        );
        let executable = format!(
            "{visible}\nfun entry(): Unit {{ run(listOf(7), listOf<Boolean>()); run(listOf(7), listOf(true, false)); run(listOf(7), listOf(false, false)) }}"
        );
        let ir = lower_to_llvm("held-owner-break.ko", &executable);
        let output = run_counted_allocations_in_order(&ir, &[0, 1, 2, 3, 4]);
        let reads = if body.contains("inside") { 5 } else { 3 };
        assert_success(&output, &b"source\n".repeat(reads));
    }
}
