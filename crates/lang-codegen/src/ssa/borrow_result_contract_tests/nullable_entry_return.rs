//! Exact ordinary Unit probe for indexed nullable entry return proof.
use super::*;

#[test]
fn indexed_nullable_entry_returns_reach_default_unit_verifier() {
    assert_indexed_nullable_entry_returns(false);
}

#[test]
fn indexed_nullable_entry_returns_forward_declared_storage_after_narrowing() {
    assert_indexed_nullable_entry_returns(true);
}

fn assert_indexed_nullable_entry_returns(narrowed: bool) {
    // Same declaration/interplay as the published dual-layout frontend positive.
    let text = r#"
        fun view(source: Int?): borrow Int? from source = source
        fun wrap(source: Int?, flag: Boolean): borrow Int? from source {
            if (flag) { return view((source)) }
            return source
        }
        fun observe(value: Int?): Unit {
            if (value == null) { println("null") }
            else if (value == 7) { println("seven") }
            else { println("wrong") }
        }
        fun run(source: Int?, flag: Boolean) { observe(wrap((source), flag)) }
        fun entry(): Unit { run(null, true); run(7, false); run(7, true); run(null, false) }
    "#;
    let guarded = text.replace("if (flag)", "if (source != null)");
    let text = if narrowed { guarded.as_str() } else { text };
    let mut sources = SourceMap::new();
    let (source, parsed) =
        crate::ssa::unit_lower_test_support::parsed(&mut sources, "nullable-mixed-return.ko", text);
    let (environment, types) = standard_environments();
    for (layout, input) in [
        SourceUnitInput::memory_document(source, &parsed),
        SourceUnitInput::new("root", "nullable-mixed-return.ko", source, &parsed),
    ]
    .into_iter()
    .enumerate()
    {
        let inputs = [input];
        let (names, typed, owned) =
            crate::ssa::unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let facts = owned.ownership().borrow_results();
        assert_eq!(facts.forwarded_source_loans().len(), 1);
        assert_eq!(facts.call_uses().len(), 1);
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|decl| decl.name() == "entry")
            .unwrap();
        let (program, entry) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            entry.id(),
        )
        .unwrap_or_else(|error| {
            panic!(
                "{error:?} {:?}",
                error.span.and_then(|s| sources.slice(s).ok())
            )
        });
        verify_program(&program).unwrap();
        let module = program.module(entry.module()).unwrap();
        let wrapper = module
            .functions
            .iter()
            .find(|f| f.name.contains("wrap"))
            .unwrap();
        let view = module
            .functions
            .iter()
            .find(|f| f.name.contains("view"))
            .unwrap()
            .id;
        let [EntityId::Loan(initial), EntityId::Loan(_)] = wrapper.blocks[0].parameters.as_slice()
        else {
            panic!("actual entry carries source then Boolean guard")
        };
        let (when_true, when_false) = match &wrapper.blocks[0].terminator.as_ref().unwrap().kind {
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } if !narrowed => (when_true, when_false),
            TerminatorKind::NullableBranch {
                when_non_null,
                when_null,
                ..
            } if narrowed => (when_non_null, when_null),
            other => panic!("expected actual qualified return split: {other:?}"),
        };
        for (mut edge, forward) in [(when_true, true), (when_false, false)] {
            let mut origin = *initial;
            let mut selected = None;
            let mut returned = false;
            for _ in 0..wrapper.blocks.len() {
                let block = wrapper.block(edge.target).unwrap();
                let i = edge
                    .arguments
                    .iter()
                    .position(|arg| *arg == EntityId::Loan(origin))
                    .expect("entry borrow on real edge");
                let EntityId::Loan(transported) = block.parameters[i] else {
                    panic!("same Entry loan carried")
                };
                origin = transported;
                for instruction in wrapper
                    .instructions
                    .iter()
                    .filter(|inst| inst.block == block.id)
                {
                    if narrowed
                        && forward
                        && matches!(instruction.operation, Operation::NullableTake { .. })
                    {
                        continue; // Copyable nullable guard may open/consume its own proof.
                    }
                    let Operation::BorrowCall {
                        callee,
                        source,
                        arguments,
                    } = &instruction.operation
                    else {
                        panic!(
                            "no synthetic payload or temporary source: {:?}",
                            instruction.operation
                        )
                    };
                    assert!(forward);
                    assert_eq!(*callee, view);
                    assert_eq!(*source, origin);
                    assert_eq!(arguments, &[EntityId::Loan(origin)]);
                    let [EntityId::Loan(result)] = instruction.results.as_slice() else {
                        panic!("actual returned shared loan")
                    };
                    assert!(selected.replace(*result).is_none());
                }
                match &block.terminator.as_ref().unwrap().kind {
                    TerminatorKind::Branch(next) => edge = next,
                    TerminatorKind::BorrowReturn { loan } => {
                        assert_eq!(*loan, selected.unwrap_or(origin));
                        assert_eq!(selected.is_some(), forward);
                        eprintln!(
                            "forward={forward}, entry={initial:?}, carried={origin:?}, actual Return={loan:?}"
                        );
                        returned = true;
                        break;
                    }
                    other => panic!("unexpected actual branch terminal: {other:?}"),
                }
            }
            assert!(returned, "branch must reach actual BorrowReturn");
        }
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        if layout != 0 && !narrowed {
            continue;
        }
        let directory = crate::native_tests::TestDirectory::create();
        let input = directory.join("entry.ll");
        let object = directory.join("entry");
        std::fs::write(&input, llvm).unwrap();
        let link = std::process::Command::new(crate::test_support::ir_clang())
            .arg(&input)
            .arg("-o")
            .arg(&object)
            .output()
            .unwrap();
        assert!(link.status.success(), "{link:?}");
        let output = std::process::Command::new(object).output().unwrap();
        crate::native_tests::boxed_enum_tests::assert_success(
            &output,
            b"null\nseven\nseven\nnull\n",
        );
    }
    // A null-guarded true edge does not prove the payload is present.
    let unsupported = text
        .replace("if (source != null)", "if (source == null)")
        .replace("if (flag)", "if (source == null)");
    let mut sources = SourceMap::new();
    let (input, parsed) = crate::ssa::unit_lower_test_support::parsed(
        &mut sources,
        "nullable-mixed-narrowed-negative.ko",
        &unsupported,
    );
    let inputs = [SourceUnitInput::memory_document(input, &parsed)];
    let (names, typed, owned) =
        crate::ssa::unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
    let entry = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|decl| decl.name() == "entry")
        .unwrap()
        .id();
    let blocked = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources, &inputs, &names, &types, &typed, &owned, entry,
    )
    .err()
    .expect("opposite guard cannot authorize the exact narrowed path");
    assert_eq!(blocked.kind, LoweringErrorKind::UnsupportedNode);
    let marker = unsupported.find("fun wrap").unwrap();
    assert_eq!(
        blocked.span.unwrap().start(),
        marker + unsupported[marker..].find("borrow").unwrap()
    );

    let wrong = text
        .replace(
            "fun wrap(source: Int?, flag: Boolean)",
            "fun wrap(source: Int?, flag: Boolean, foreign: Int?)",
        )
        .replace("return source\n        }", "return foreign\n        }")
        .replace(
            "observe(wrap((source), flag))",
            "observe(wrap((source), flag, source))",
        );
    let error = crate::native_tests::boxed_enum_tests::unit_source::UnitSource::analyze(
        "nullable-mixed-wrong-root.ko",
        &wrong,
    )
    .err()
    .expect("a single foreign arm cannot forward the declared root");
    assert!(
        error.report.diagnostics.iter().any(|(stage, diagnostic)| {
            let span = diagnostic.primary_span();
            *stage == "ownership"
                && diagnostic.code().to_string() == "L0162"
                && &wrong[span.start()..span.end()] == "foreign"
        }),
        "{error:?}"
    );
}
