//! Legal same-round rewrite of the old sibling-source lexical escape fixture.
use super::*;

#[test]
fn sibling_same_round_owned_wrapper_can_retire_both_real_shared_captures() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(flags: List<Boolean>) {
for (_ in flags) { val xs = listOf(1)
val g: () -> Unit = { read(xs) }
val h: () -> Unit = { read(xs) }
val f: move () -> Unit = move { val first = g()
val second = h() }
val used = f()
break } }";
    let mut failures = Vec::new();
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("same-round-siblings.ko", SOURCE)
        } else {
            UnitSource::analyze("same-round-siblings.ko", SOURCE)
        };
        let unit = match unit {
            Ok(unit) => unit,
            Err(error) => {
                failures.push(format!("{rooted}: frontend {error:?}"));
                continue;
            }
        };
        unit.assert_frontend_clean();
        use lang_frontend::ownership_checking::{
            ClosureCaptureEffect as Effect, ClosureCaptureMode as Mode,
        };
        let captures = unit.ownership().captures();
        let shared: Vec<_> = captures
            .iter()
            .filter(|c| c.mode() == Mode::Shared && c.effect() == Effect::Borrow)
            .collect();
        let moved: Vec<_> = captures
            .iter()
            .filter(|c| c.mode() == Mode::Owned && c.effect() == Effect::Move)
            .collect();
        let [g, h] = shared.as_slice() else {
            panic!("two actual child captures");
        };
        let [left, right] = moved.as_slice() else {
            panic!("two owning parent fields");
        };
        assert_ne!(g.lambda(), h.lambda());
        assert_eq!(g.source(), h.source());
        assert_ne!(left.source(), right.source());
        assert_eq!(left.lambda(), right.lambda());
        eprintln!(
            "{rooted}: verified distinct child formations with same original shared source, actual drops {:?}",
            unit.ownership().drops()
        );
        match unit.lower_entry(unit.declaration("run", SymbolKind::Function)) {
            Ok((program, entry)) => {
                crate::ssa::verify::verify_program(&program).unwrap();
                crate::llvm::render_verified_program(&program).unwrap();
                let run = program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap();
                let forms: Vec<_> = run
                    .instructions
                    .iter()
                    .filter(|i| matches!(i.operation, Operation::ClosureConstruct { .. }))
                    .collect();
                let [g, h, wrapper] = forms.as_slice() else {
                    panic!("exact physical child and wrapper layouts");
                };
                let trace = |formation: &crate::ssa::model::Instruction| {
                    let Operation::ClosureConstruct { captures, .. } = &formation.operation else {
                        unreachable!();
                    };
                    let [ClosureCaptureOperand::Shared(loan)] = captures.as_slice() else {
                        panic!("exact shared physical child");
                    };
                    let place = run
                        .instructions
                        .iter()
                        .find_map(|i| match i.operation {
                            Operation::BorrowBegin { place, .. }
                                if i.results == [EntityId::Loan(*loan)] =>
                            {
                                Some(place)
                            }
                            _ => None,
                        })
                        .unwrap();
                    let owner = run
                        .instructions
                        .iter()
                        .find_map(|i| match i.operation {
                            Operation::RootPlace { owner }
                                if i.results == [EntityId::Place(place)] =>
                            {
                                Some(owner)
                            }
                            _ => None,
                        })
                        .unwrap();
                    (*loan, owner)
                };
                let (a, root) = trace(g);
                let (b, same) = trace(h);
                assert_ne!(a, b);
                assert_eq!(root, same);
                let Operation::ClosureConstruct { captures, .. } = &wrapper.operation else {
                    unreachable!();
                };
                let owned = |formation: &crate::ssa::model::Instruction| {
                    let [EntityId::Value(value)] = formation.results.as_slice() else {
                        panic!("formed closure");
                    };
                    ClosureCaptureOperand::Owned(*value)
                };
                assert_eq!(captures, &[owned(g), owned(h)]);
                let [EntityId::Value(wrapped)] = wrapper.results.as_slice() else {
                    panic!("real wrapper");
                };
                let call = run.instructions.iter().find(|i| matches!(i.operation, Operation::CallableInvoke { callable, .. } if callable == *wrapped)).unwrap();
                let retire = |owner| {
                    let hits: Vec<_> = run
                        .instructions
                        .iter()
                        .filter(|i| i.operation == Operation::Drop { owner })
                        .collect();
                    let [retire] = hits.as_slice() else {
                        panic!("a unique physical retirement");
                    };
                    *retire
                };
                let end = retire(*wrapped);
                let source = retire(root);
                assert!(call.id.index() < end.id.index() && end.id.index() < source.id.index());
            }
            Err(error) => failures.push(format!(
                "{rooted}: {:?} {:?} {:?}",
                error.kind,
                error.span,
                error.span.map(|s| unit.sources().slice(s))
            )),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
