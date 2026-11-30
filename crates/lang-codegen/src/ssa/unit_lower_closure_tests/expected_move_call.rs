//! Inspect the actual callback loan and environment drop on ordinary Unit SSA.
use super::*;
use crate::ssa::{model::Origin, verify::verify_program};
use lang_frontend::name_resolution::SymbolKind;

#[test]
fn contextual_move_callback_loan_ends_before_its_own_environment_drop() {
    let text = r#"fun apply(callback: (Int) -> Boolean): Unit {}
fun entry(): Unit {
    val localLabel = "local"
    val argumentLabel = "argument"
    val contextual: (Int) -> Boolean = move { localIndex -> localLabel == "local" && localIndex == 0 }
    apply(contextual)
    apply(move { argumentIndex -> argumentLabel == "argument" && argumentIndex == 0 })
}"#;
    let mut sources = SourceMap::new();
    let (source, file) = parsed(&mut sources, "closures.ko", text);
    let (ne, te) = standard_environments();
    for input in [
        SourceUnitInput::memory_document(source, &file),
        SourceUnitInput::new("root", "closures.ko", source, &file),
    ] {
        let inputs = [input];
        let (names, typed, owned) = analyze(&sources, &inputs, &ne, &te);
        let entry_declaration = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "entry" && decl.kind() == SymbolKind::Function)
            .unwrap()
            .id();
        let (program, entry) = lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &te,
            &typed,
            &owned,
            entry_declaration,
        )
        .expect("ordinary contextual move callback lowers");
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        let mut releases = Vec::new();
        for (expected_call, preceding_label) in [
            ("apply(contextual)", "localLabel"),
            (
                "apply(move { argumentIndex -> argumentLabel == \"argument\" && argumentIndex == 0 })",
                "argumentLabel",
            ),
        ] {
            let calls = function
                .instructions
                .iter()
                .filter(|ins| matches!(&ins.operation, Operation::DirectCall { .. })
                    && matches!(ins.origin, Origin::Source(span) if sources.slice(span) == Ok(expected_call)))
                .collect::<Vec<_>>();
            let [call] = calls.as_slice() else {
                panic!("one call for {expected_call}: {}", render_program(&program));
            };
            let Operation::DirectCall { arguments, .. } = &call.operation else {
                unreachable!()
            };
            let [EntityId::Loan(argument)] = arguments.as_slice() else {
                panic!("one callback loan at {expected_call}: {arguments:?}");
            };
            let block = function.block(call.block).expect("call block");
            let position = |id| {
                block
                    .instructions
                    .iter()
                    .position(|current| *current == id)
                    .expect("call, loan end, and owner drop share the same path")
            };
            let endings = function
                .instructions
                .iter()
                .filter(|ins| matches!(ins.operation, Operation::BorrowEnd { loan } if loan == *argument))
                .collect::<Vec<_>>();
            let [end] = endings.as_slice() else {
                panic!(
                    "one physical callback borrow end: {}",
                    render_program(&program)
                );
            };
            let constructions = function
                .instructions
                .iter()
                .filter(|ins| {
                    matches!(ins.operation, Operation::ClosureConstruct { .. })
                        && matches!(ins.origin, Origin::Source(span)
                        if sources.slice(span).is_ok_and(|text| text.contains(preceding_label)))
                })
                .collect::<Vec<_>>();
            let [construct] = constructions.as_slice() else {
                panic!(
                    "one source-authored closure construction per call: {}",
                    render_program(&program)
                );
            };
            let [EntityId::Value(owner)] = construct.results.as_slice() else {
                panic!("one closure owner");
            };
            let drops = function.instructions.iter().filter(|ins| matches!(ins.operation, Operation::Drop { owner: actual } if actual == *owner)).collect::<Vec<_>>();
            let [drop] = drops.as_slice() else {
                panic!("one drop for its closure: {}", render_program(&program));
            };
            assert!(position(call.id) < position(end.id));
            assert!(position(end.id) < position(drop.id));
            releases.push(drop.id);
        }
        assert_ne!(
            releases[0], releases[1],
            "the callbacks have distinct cleanup"
        );
        crate::llvm::render_verified_program(&program).expect("callback order verifies in LLVM");
    }
}
