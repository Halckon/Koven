//! Exact ordinary VPL-01 source-to-physical test through normal assembly,
//! routing, verification and LLVM (no selected private route).
use super::*;
use crate::ssa::{
    model::{
        Definition, EntityId, Operation,
        definition::{PrivateInlineConsumer, PrivateInlineParent},
    },
    unit_lower_test_support::{analyze, declaration, parsed},
    verify::{VerifyErrorKind, VerifyLocation, verify_program},
};
use lang_frontend::{name_resolution::SourceUnitInput, type_checking::standard_environments};

const PREFIX: &str = r#"package p
class R(var n: Int) { deinit() { println("dR") } }
value class V(var xs: MutableList<Int>, var r: R)
value class W(var xs: MutableList<Int>, var s: String)
fun push(inout xs: MutableList<Int>, own n: Int): Unit { xs.add(n) }
fun mark(): Int { println("mark"); return 4 }
fun indexArg(i: Int): Int { println("index"); return i }
fun appendArg(i: Int): Int { println("argument"); return i }
"#;

fn lower(
    text: &str,
    rooted: bool,
    sibling: Option<&str>,
) -> Result<(Program, FunctionId), LoweringError> {
    let mut sources = SourceMap::new();
    let (id, file) = parsed(&mut sources, "p/main.ko", text);
    let extra = sibling.map(|text| parsed(&mut sources, "p/helper.ko", text));
    let mut inputs = vec![if rooted {
        SourceUnitInput::new("root", "p/main.ko", id, &file)
    } else {
        SourceUnitInput::memory_document(id, &file)
    }];
    if let Some((id, file)) = &extra {
        assert!(
            rooted,
            "multiple authored input files require a rooted Project"
        );
        inputs.push(SourceUnitInput::new("root", "p/helper.ko", *id, file));
    }
    let (names_env, types_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &names_env, &types_env);
    let entry = declaration(&names, "p", "f");
    let (result, routes) = crate::ssa::refine::observe_routing(|| {
        lower_unit_from_facts(
            &sources,
            &inputs,
            &names,
            typed.types(),
            owned.ownership(),
            None,
            entry,
        )
    });
    let (program, function) = result?;
    let caller = program
        .module(function.module())
        .unwrap()
        .function(function)
        .unwrap();
    if !caller.private_inline_receipts.is_empty() {
        assert_eq!(caller.private_inline_receipts.len(), 1);
        assert!(
            routes.contains(&caller.name),
            "selected VPL caller did not use actual Refine: {routes:?}"
        );
    }
    Ok((program, function))
}

#[test]
fn vpl01_actual_ordinary_builder_and_llvm_are_exact() {
    let cases = [
        "fun f(inout x: V) { x.xs.add(2) }",
        "fun f(inout x: V) { push(&x.xs, 3) }",
        r#"fun f(i: Int) { val vs = mutableListOf(V(mutableListOf(1), R(8))); vs[i].xs.add(4); println("${vs.size}") }"#,
        "fun f(inout vs: MutableList<V>) { push(&vs[0].xs, 5) }",
        "fun f(inout vs: MutableList<V>) { push(&vs[0].xs, mark()) }",
        r#"fun f() { val vs = mutableListOf(V(mutableListOf(1), R(8))); vs[indexArg(0)].xs.add(appendArg(4)); println("${vs.size}") }"#,
        r#"fun f() { val vs = mutableListOf(V(mutableListOf(1), R(8))); vs[indexArg(0)].xs.add(4); println("${vs.size}") }"#,
        r#"fun f() { val vs = mutableListOf(V(mutableListOf(1), R(8))); vs[0].xs.add(appendArg(4)); println("${vs.size}") }"#,
    ];
    for rooted in [false, true] {
        for (ordinal, body) in cases.iter().enumerate() {
            let text = format!("{PREFIX}{body}");
            let (mut program, function_id) = lower(&text, rooted, None)
                .unwrap_or_else(|err| panic!("rooted={rooted} case={ordinal}: {err:?}"));
            verify_program(&program).expect("original verified real Builder");
            let function = program
                .module(function_id.module())
                .unwrap()
                .function(function_id)
                .unwrap();
            assert_eq!(
                function.private_inline_receipts.len(),
                1,
                "actual normal route omitted VPL receipt"
            );
            let (&child, row) = function.private_inline_receipts.iter().next().unwrap();
            let receipt = row.receipt;
            assert_eq!(receipt.field_index, 0);
            assert!(
                matches!(function.instruction(receipt.formation).unwrap().operation,
                Operation::PrivateExclusiveInlineFieldLoan(projection)
                if projection.base == receipt.parent && projection.field == receipt.field_index)
            );
            assert!(
                matches!(function.instruction(receipt.end).unwrap().operation, Operation::BorrowEnd { loan } if loan == child)
            );
            assert_eq!(
                function
                    .instruction(receipt.formation)
                    .unwrap()
                    .results
                    .as_slice(),
                &[EntityId::Loan(child)]
            );
            match receipt.use_ {
                PrivateInlineConsumer::Append { element } => {
                    assert!(
                        matches!(function.instruction(receipt.consumer).unwrap().operation, Operation::ContainerAppendInout { loan, element: written } if loan == child && written == element)
                    );
                }
                PrivateInlineConsumer::Direct { callee, parameter } => {
                    assert!(
                        matches!(&function.instruction(receipt.consumer).unwrap().operation, Operation::DirectCall { callee: actual, receiver: None, arguments } if *actual == callee && arguments.get(parameter) == Some(&EntityId::Loan(child)))
                    );
                }
            }
            let ir = crate::llvm::render_verified_program(&program).expect("actual verified LLVM");
            let actor = format!("@f{}.", function_id.index());
            let body = ir
                .lines()
                .skip_while(|line| !(line.starts_with("define ") && line.contains(&actor)))
                .skip(1)
                .take_while(|line| *line != "}")
                .map(str::trim)
                .collect::<Vec<_>>();
            let parent = match receipt.parent_origin {
                PrivateInlineParent::Parameter { .. } => format!("%l{}", receipt.parent.index()),
                PrivateInlineParent::Element { place, .. } => format!("%p{}.slot", place.index()),
            };
            let prefix = format!("%l{} = getelementptr inbounds ", child.index());
            let suffix = format!(", ptr {parent}, i32 0, i32 {}", receipt.field_index);
            assert_eq!(
                body.iter()
                    .filter(|line| line.starts_with(&prefix) && line.ends_with(&suffix))
                    .count(),
                1,
                "{ir}"
            );
            if let PrivateInlineConsumer::Append { .. } = receipt.use_ {
                let header = format!("%append.i{}.header = load ", receipt.consumer.index());
                let child_ptr = format!(", ptr %l{}, align ", child.index());
                assert_eq!(
                    body.iter()
                        .filter(|line| line.starts_with(&header) && line.contains(&child_ptr))
                        .count(),
                    1,
                    "{ir}"
                );
            }
            if ordinal == 4 {
                // The early bounds-check instruction is emitted before evaluating
                // the authored scalar helper and the actual append/direct consumer.
                let check = function
                    .instructions
                    .iter()
                    .position(|inst| {
                        matches!(inst.operation, Operation::ContainerElementPlace { .. })
                    })
                    .unwrap();
                let helper = function.instructions.iter().position(|inst| matches!(&inst.operation, Operation::DirectCall { callee, .. } if program.module(callee.module()).unwrap().function(*callee).unwrap().name.contains("mark"))).unwrap();
                assert!(check < helper && helper < receipt.formation.index());
            }
            if ordinal >= 5 {
                let check = function
                    .instructions
                    .iter()
                    .position(|inst| {
                        matches!(inst.operation, Operation::ContainerElementPlace { .. })
                    })
                    .expect("early checked element reservation");
                let helper = |name: &str| {
                    let matching = function
                        .instructions
                        .iter()
                        .enumerate()
                        .filter_map(|(index, inst)| {
                            let Operation::DirectCall { callee, .. } = inst.operation else {
                                return None;
                            };
                            program
                                .module(callee.module())
                                .unwrap()
                                .function(callee)
                                .unwrap()
                                .name
                                .contains(name)
                                .then_some(index)
                        })
                        .collect::<Vec<_>>();
                    assert!(
                        matching.len() <= 1,
                        "computed operand must not be re-evaluated"
                    );
                    matching.first().copied()
                };
                let index_call = helper("indexArg");
                let append_call = helper("appendArg");
                assert_eq!(index_call.is_some(), ordinal != 7);
                assert_eq!(append_call.is_some(), ordinal != 6);
                assert!(check < receipt.formation.index());
                if let Some(index) = index_call {
                    assert!(
                        index < check,
                        "index must be evaluated before its first bounds check"
                    );
                }
                if let Some(append) = append_call {
                    assert!(
                        check < append && append < receipt.formation.index(),
                        "early bounds check precedes the later argument and exclusive formation"
                    );
                }
            }
            // A genuine emitted receipt must still reject a changed field, even
            // when its mutable physical receipt is changed consistently.
            let function = program
                .module_mut(function_id.module())
                .unwrap()
                .function_mut(function_id)
                .unwrap();
            let Operation::PrivateExclusiveInlineFieldLoan(projection) =
                &mut function.instructions[receipt.formation.index()].operation
            else {
                panic!("projection")
            };
            projection.field = 1;
            function
                .private_inline_receipts
                .get_mut(&child)
                .unwrap()
                .receipt
                .field_index = 1;
            let error = verify_program(&program).expect_err("actual field substitution rejected");
            // Field 1 is R, not MutableList<Int>. The ordinary type verifier
            // must reject that ill-typed loan before ownership verification.
            assert!(
                error.errors.iter().any(|error| error.location
                    == VerifyLocation::Instruction(receipt.formation)
                    && matches!(
                        error.kind,
                        VerifyErrorKind::OperationContract {
                            reason: "operand and result types do not match the operation contract"
                        }
                    )),
                "{error:?}"
            );
            assert!(crate::llvm::render_verified_program(&program).is_err());

            // Restore the entirely well-typed operation and mutable physical
            // receipt. Now change only the field's authored source identity,
            // to a different real span in the same validated source.
            let function = program
                .module_mut(function_id.module())
                .unwrap()
                .function_mut(function_id)
                .unwrap();
            let Operation::PrivateExclusiveInlineFieldLoan(projection) =
                &mut function.instructions[receipt.formation.index()].operation
            else {
                panic!("projection")
            };
            projection.field = receipt.field_index;
            let mutable = &mut function
                .private_inline_receipts
                .get_mut(&child)
                .unwrap()
                .receipt;
            *mutable = receipt;
            assert_ne!(receipt.field_span, receipt.nominal_span);
            mutable.field_span = receipt.nominal_span;
            let error =
                verify_program(&program).expect_err("actual frozen source substitution rejected");
            assert!(error.errors.iter().any(|error| error.location == VerifyLocation::Instruction(receipt.formation)
                && matches!(error.kind, VerifyErrorKind::OperationContract { reason: "private inline field projection must match its frozen exact receipt" })), "{error:?}");
            assert!(crate::llvm::render_verified_program(&program).is_err());
        }
    }
}

/// A neighbor may already be supported by an existing lowering family (for
/// example, a value with a vacatable String sibling). No new VPL capability
/// may be issued, and any successful legacy artifact must still independently
/// verify. Internal errors are never accepted as expected rejections.
fn expect_source_rejection(source: &str, rooted: bool, sibling: Option<&str>) {
    match lower(source, rooted, sibling) {
        Ok((program, _)) => {
            assert!(
                program
                    .modules
                    .iter()
                    .flat_map(|module| &module.functions)
                    .all(|function| function.private_inline_receipts.is_empty()),
                "unapproved VPL source admitted: {source}"
            );
            verify_program(&program).expect("neighbor ordinary SSA");
            crate::llvm::render_verified_program(&program).expect("neighbor ordinary LLVM");
        }
        Err(error) => assert!(
            matches!(error.kind, LoweringErrorKind::UnsupportedNode) && error.span.is_some(),
            "unexpected rejection rooted={rooted}: {source}: {error:?}"
        ),
    }
}

#[test]
fn vpl01_actual_ordinary_builder_rejects_unapproved_sources() {
    for rooted in [false, true] {
        for body in [
            "fun f(inout x: W) { x.xs.add(2) }",
            "fun f(inout x: V) { x.xs.add(2); x.xs.add(3) }",
            r#"fun f(inout x: V) { println("prefix"); x.xs.add(2) }"#,
            r#"fun f() { val cb: () -> Unit = { val vs = mutableListOf(V(mutableListOf(1), R(8))); vs[0].xs.add(9); println("${vs.size}") }; cb() }"#,
            r#"fun f() { var vs = mutableListOf(V(mutableListOf(1), R(8))); vs = mutableListOf(V(mutableListOf(2), R(9))); vs[0].xs.add(9); println("${vs.size}") }"#,
        ] {
            let source = format!("{PREFIX}{body}");
            expect_source_rejection(&source, rooted, None);
        }
    }
    // A second memory document is not a valid single-source layout. Exercise
    // cross-source dispatch using two genuine rooted authored source files.
    let source = format!("{PREFIX}fun f(inout vs: MutableList<V>) {{ push(&vs[0].xs, other()) }}");
    expect_source_rejection(&source, true, Some("package p\nfun other(): Int = 4"));
}

/// Actual ordinary formed source-to-physical identities, not synthetic IDs.
/// An additional independent owned list is only read in the suffix; the
/// selected local list is the sole mutated root, with exactly one child loan.
#[test]
fn vpl01_ordinary_issued_root_index_and_append_identity_reject_swaps() {
    let source = format!(
        r#"{PREFIX}fun f(i: Int, n: Int, own spare: MutableList<V>) {{
        val vs = mutableListOf(V(mutableListOf(1), R(8)))
        vs[i].xs.add(n)
        println("${{vs.size}}")
        println("${{spare.size}}")
    }}"#
    );
    for rooted in [false, true] {
        for mutation in 0..3 {
            let (mut program, id) =
                lower(&source, rooted, None).expect("ordinary VPL selected root");
            let function = program
                .module_mut(id.module())
                .unwrap()
                .function_mut(id)
                .unwrap();
            assert_eq!(function.private_inline_receipts.len(), 1);
            let (&child, authorization) = function.private_inline_receipts.iter().next().unwrap();
            let receipt = authorization.receipt;
            let PrivateInlineParent::Element {
                owner,
                place,
                index,
            } = receipt.parent_origin
            else {
                panic!("ordinary element")
            };
            let PrivateInlineConsumer::Append { element } = receipt.use_ else {
                panic!("append")
            };
            let spare = function.blocks[0].parameters[2];
            assert!(matches!(spare, EntityId::Value(_)) && owner != spare);
            assert_eq!(
                function.entity(spare).unwrap().ty,
                function.entity(owner).unwrap().ty
            );
            assert_ne!(index, element);
            assert_eq!(
                function.entity(EntityId::Value(index)).unwrap().ty,
                function.entity(EntityId::Value(element)).unwrap().ty
            );
            let Definition::InstructionResult {
                instruction: place_instruction,
                ..
            } = function.entity(EntityId::Place(place)).unwrap().definition
            else {
                panic!("actual element place")
            };
            let row = &mut function
                .private_inline_receipts
                .get_mut(&child)
                .unwrap()
                .receipt;
            match mutation {
                0 => {
                    let Operation::ContainerElementPlace { owner: actual, .. } =
                        &mut function.instructions[place_instruction.index()].operation
                    else {
                        panic!("actual place")
                    };
                    *actual = spare;
                    row.parent_origin = PrivateInlineParent::Element {
                        owner: spare,
                        place,
                        index,
                    };
                }
                1 => {
                    let Operation::ContainerElementPlace { index: actual, .. } =
                        &mut function.instructions[place_instruction.index()].operation
                    else {
                        panic!("actual index")
                    };
                    *actual = element;
                    row.parent_origin = PrivateInlineParent::Element {
                        owner,
                        place,
                        index: element,
                    };
                }
                _ => {
                    let Operation::ContainerAppendInout {
                        element: actual, ..
                    } = &mut function.instructions[receipt.consumer.index()].operation
                    else {
                        panic!("actual append")
                    };
                    *actual = index;
                    row.use_ = PrivateInlineConsumer::Append { element: index };
                }
            }
            let error = verify_program(&program).expect_err("actual issued identity substitution");
            assert!(error.errors.iter().any(|error| error.location == VerifyLocation::Instruction(receipt.formation)
                && matches!(error.kind, VerifyErrorKind::OperationContract { reason: "private inline field projection must match its frozen exact receipt" })), "{error:?}");
            assert!(crate::llvm::render_verified_program(&program).is_err());
        }
    }
}
