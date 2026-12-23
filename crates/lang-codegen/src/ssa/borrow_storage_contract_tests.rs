//! 查询未改写的普通源码 SSA，校验通用 storage 和实际投影的 shared 合同。
use super::{borrow_memory_test_support::single, model::*, verify::verify_program};

#[test]
fn borrowed_last_use_direct_place_alias_preserves_parent_and_permission_restore() {
    let text = "fun view(source: String): borrow String from source = source\nfun consume(own source: String) {}\nfun entry() { val source = \"kept\"; borrow val parent = view(source); borrow val alias = parent; println(alias); consume(source) }";
    for result in [single(text), unit(text)] {
        let program = result.unwrap();
        assert_alias_dependencies(&program);
        crate::llvm::render_verified_program(&program).unwrap();
    }
}

#[test]
fn borrowed_direct_alias_single_and_unit_preserve_real_parent_and_cleanup_order() {
    for case in crate::native_borrow_last_use_cases::alias_cases() {
        for (label, result) in [("single", single(case.source)), ("unit", unit(case.source))] {
            let program = result.unwrap_or_else(|error| panic!("{}/{label}: {error:?}", case.name));
            assert_alias_dependencies(&program);
            crate::llvm::render_verified_program(&program).unwrap();
        }
    }
}

#[test]
fn stable_root_alias_cfg_is_independent_of_unrelated_ownership_primitives() {
    for probe in [
        r#"fun probe(own flag: Boolean): Unit {
    val owner = "kept".clone()
    block { borrow val item = owner; println(item) }
    if (flag) { println("after") }
}
fun entry() { probe(true); probe(false) }"#,
        r#"fun probe(own owner: String, own flag: Boolean): Unit {
    borrow val item = ((owner))
    if (flag) { println(item); return }
    println(item)
}
fun entry() { probe("kept".clone(), true); probe("kept".clone(), false) }"#,
        r#"fun probe(owner: String, own flag: Boolean): Unit {
    borrow val item = ((owner))
    if (flag) { println(item); return }
    println(item)
}
fun entry() { probe("kept".clone(), true); probe("kept".clone(), false) }"#,
    ] {
        let sibling =
            format!("{probe}\nfun unrelated(): Unit {{ var a = 1; var b = 2; swap(&a, &b) }}");
        let nested = probe.replacen(
            "    if (flag)",
            "    val unrelated: () -> Unit = { var a = 1; var b = 2; swap(&a, &b) }\n    if (flag)",
            1,
        );
        for source in [probe, &sibling, &nested] {
            for lower in [single, unit] {
                let program = lower(source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
                verify_program(&program).unwrap();
                crate::llvm::render_verified_program(&program).unwrap();
                let probe = program.modules[0]
                    .functions
                    .iter()
                    .find(|function| function.name.contains(".probe."))
                    .unwrap();
                let operations = || {
                    probe
                        .instructions
                        .iter()
                        .map(|instruction| &instruction.operation)
                };
                assert!(operations().any(|op| matches!(
                    op,
                    Operation::BorrowBegin { .. } | Operation::SharedReborrow { .. }
                )));
                assert!(operations().any(|op| matches!(op, Operation::BorrowEnd { .. })));
                assert!(probe.blocks.iter().any(|block| matches!(
                    block.terminator.as_ref().map(|terminator| &terminator.kind),
                    Some(TerminatorKind::Conditional { .. })
                )));
            }
        }
    }
}

#[test]
fn stable_child_aliases_keep_their_parent_across_cfg_layouts() {
    for (probe, depth) in [
        (
            r#"fun view(source: String): borrow String from source = source
fun probe(own flag: Boolean): Unit {
    val owner = "kept".clone()
    block {
        borrow val parent = view(owner)
        borrow val item = ((parent))
        println(item)
    }
    if (flag) { println("after") }
}
fun entry() { probe(true); probe(false) }"#,
            1,
        ),
        (
            r#"fun probe(owner: String, own flag: Boolean): Unit {
    borrow val parent = owner
    borrow val child = ((parent))
    borrow val item = child
    if (flag) { println(item); return }
    println(item)
}
fun entry() { probe("early".clone(), true); probe("normal".clone(), false) }"#,
            3,
        ),
    ] {
        let sibling =
            format!("{probe}\nfun unrelated(): Unit {{ var a = 1; var b = 2; swap(&a, &b) }}");
        for source in [probe, &sibling] {
            for lower in [single, unit] {
                let program = lower(source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
                verify_program(&program).unwrap();
                crate::llvm::render_verified_program(&program).unwrap();
                let probe = program.modules[0]
                    .functions
                    .iter()
                    .find(|function| function.name.contains(".probe."))
                    .unwrap();
                let chain: Vec<_> = probe
                    .instructions
                    .iter()
                    .filter_map(|instruction| {
                        let Operation::SharedReborrow { source } = instruction.operation else {
                            return None;
                        };
                        let [EntityId::Loan(child)] = instruction.results.as_slice() else {
                            panic!("one child result");
                        };
                        Some((source, *child))
                    })
                    .collect();
                assert_eq!(chain.len(), depth);
                assert!(chain.windows(2).all(|pair| pair[0].1 == pair[1].0));
                if depth == 1 {
                    let call = probe
                        .instructions
                        .iter()
                        .find(|instruction| {
                            matches!(instruction.operation, Operation::BorrowCall { .. })
                        })
                        .expect("the parent comes from view");
                    assert_eq!(call.results, [EntityId::Loan(chain[0].0)]);
                }
            }
        }
    }
}

#[test]
fn map_child_alias_keeps_the_compatibility_gate_before_reachability() {
    let source = r#"fun probe(owner: Map<String, String>, own flag: Boolean): Unit {
    borrow val parent = owner
    borrow val child = parent
    if (flag) { val count = child.size; println("branch") }
}
fun entry() {}"#;
    for source in [source.to_owned(), source.replace("Map<", "MutableMap<")] {
        let control = r#"if (flag) { val count = child.size; println("branch") }"#;
        for (lower, prefix_len) in [(single as fn(&str) -> _, 0), (unit, "package p\n".len())] {
            let error = lower(&source).err().expect("retained Map alias gate");
            assert_eq!(error.kind, super::LoweringErrorKind::UnsupportedNode);
            let span = error.span.expect("original compatibility error range");
            let start = source.find(control).unwrap() + prefix_len;
            assert_eq!((span.start(), span.end()), (start, start + control.len()));
        }
    }
}

#[test]
fn inout_root_alias_ends_before_the_caller_takes_its_value_back() {
    let source = r#"fun probe(inout owner: String): Unit {
    borrow val item = ((owner))
    println(item)
}
fun entry() { var owner = "kept".clone(); probe(&owner) }"#;
    let sibling =
        format!("{source}\nfun unrelated(): Unit {{ var a = 1; var b = 2; swap(&a, &b) }}");
    for text in [source, &sibling] {
        for lower in [single, unit] {
            let program = lower(text).expect("Inout String may be synchronously reborrowed");
            verify_program(&program).unwrap();
            let module = &program.modules[0];
            let probe = module
                .functions
                .iter()
                .find(|f| f.name.contains("probe"))
                .unwrap();
            assert!(probe.instructions.iter().any(|instruction| matches!(
                instruction.operation,
                Operation::SharedReborrow { .. }
            )));
            let entry = module
                .functions
                .iter()
                .find(|f| f.name.contains("entry"))
                .unwrap();
            assert!(entry.instructions.iter().any(|instruction| matches!(
                instruction.operation,
                Operation::RootPlaceTake { .. }
            )));
        }
    }
}

#[test]
fn borrowed_stable_place_single_and_unit_use_real_storage_and_ordered_ends() {
    for case in crate::native_borrow_place_cases::cases() {
        for (label, result) in [("single", single(case.source)), ("unit", unit(case.source))] {
            let program = result.unwrap_or_else(|error| panic!("{}/{label}: {error:?}", case.name));
            assert_alias_dependencies(&program);
            let entry = program.modules[0]
                .functions
                .iter()
                .find(|f| f.name.contains("entry"))
                .unwrap();
            assert!(!entry.instructions.iter().any(|i| matches!(
                i.operation,
                Operation::Copy { .. } | Operation::SharedRetain { .. }
            )));
            crate::llvm::render_verified_program(&program).unwrap();
        }
    }
}

fn assert_alias_dependencies(program: &Program) {
    verify_program(program).unwrap();
    let entry = program.modules[0]
        .functions
        .iter()
        .find(|f| f.name.contains("entry"))
        .unwrap();
    let end = |loan| {
        let ends = entry.instructions.iter().enumerate().filter_map(|(i, instruction)|
            matches!(instruction.operation, Operation::BorrowEnd { loan: ended } if ended == loan).then_some(i)).collect::<Vec<_>>();
        assert_eq!(ends.len(), 1, "each real loan must end exactly once");
        ends[0]
    };
    let mut aliases = 0;
    for (index, instruction) in entry.instructions.iter().enumerate() {
        let source = match instruction.operation {
            Operation::SharedReborrow { source } => {
                aliases += 1;
                source
            }
            Operation::BorrowCall { source, .. } | Operation::MapRequireValue { source, .. } => {
                source
            }
            Operation::SharedFieldLoan { base, .. }
            | Operation::SharedHeapFieldLoan { base, .. } => base,
            _ => continue,
        };
        let [EntityId::Loan(child)] = instruction.results.as_slice() else {
            panic!("real child loan")
        };
        assert_ne!(*child, source);
        assert!(index < end(*child) && end(*child) < end(source));
        if matches!(instruction.operation, Operation::SharedReborrow { .. }) {
            assert_eq!(
                entry.entity(EntityId::Loan(*child)).unwrap().ty,
                entry.entity(EntityId::Loan(source)).unwrap().ty
            );
        }
        for (i, operation) in entry.instructions.iter().enumerate().skip(index + 1) {
            if matches!(operation.operation, Operation::MapPut { .. })
                || matches!(&operation.operation, Operation::DirectCall { arguments, .. } if arguments.iter().any(|a| matches!(a, EntityId::Value(_))))
            {
                assert!(
                    end(source) < i,
                    "source lease ends before owned delivery/mutation"
                );
            }
        }
    }
    assert!(aliases > 0);
}

#[test]
fn borrowed_last_use_single_and_unit_preserve_real_dependencies_and_cleanup_order() {
    for case in crate::native_borrow_last_use_cases::cases() {
        for (label, program) in [("single", single(case.source)), ("unit", unit(case.source))] {
            let program =
                program.unwrap_or_else(|error| panic!("{}/{label}: {error:?}", case.name));
            verify_program(&program).unwrap();
            let module = &program.modules[0];
            let entry = module
                .functions
                .iter()
                .find(|f| f.name.contains("entry"))
                .unwrap();
            let end = |loan| {
                let ends = entry.instructions.iter().enumerate().filter_map(|(i, instruction)|
                    matches!(instruction.operation, Operation::BorrowEnd { loan: ended } if ended == loan).then_some(i)).collect::<Vec<_>>();
                assert_eq!(ends.len(), 1, "{}/{label}: one real loan end", case.name);
                ends[0]
            };
            let mut calls = Vec::new();
            for (index, instruction) in entry.instructions.iter().enumerate() {
                let source = match instruction.operation {
                    Operation::BorrowCall { source, .. }
                    | Operation::MapRequireValue { source, .. } => source,
                    _ => continue,
                };
                let [EntityId::Loan(result)] = instruction.results.as_slice() else {
                    panic!("shared result")
                };
                assert!(index < end(*result) && end(*result) < end(source));
                assert_eq!(
                    entry.entity(EntityId::Loan(*result)).unwrap().ty,
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: entry
                            .entity(EntityId::Loan(*result))
                            .unwrap()
                            .ty
                            .semantic_type()
                    }
                );
                calls.push((source, *result));
                if matches!(instruction.operation, Operation::MapRequireValue { .. }) {
                    let later_mutations = entry
                        .instructions
                        .iter()
                        .enumerate()
                        .filter(|(i, operation)| {
                            *i > index && matches!(operation.operation, Operation::MapPut { .. })
                        })
                        .collect::<Vec<_>>();
                    assert!(
                        later_mutations.iter().all(|(i, _)| end(source) < *i),
                        "slot must end before later Map mutation"
                    );
                }
            }
            assert!(!calls.is_empty());
            if case.name == "last-use-chain" {
                assert_eq!(calls.len(), 3);
                assert_eq!(calls[1].0, calls[0].1);
                assert_eq!(calls[2].0, calls[1].1);
                let print = entry.instructions.iter().position(|i|
                    matches!(i.operation, Operation::PrintString { value } if value == calls[2].1)).unwrap();
                let consume = entry
                    .instructions
                    .iter()
                    .position(|i| matches!(i.operation, Operation::DirectCall { .. }))
                    .unwrap();
                assert!(print < end(calls[2].1) && end(calls[0].0) < consume);
            }
            for function in module
                .functions
                .iter()
                .filter(|f| f.borrow_return.is_some())
            {
                assert!(!function.instructions.iter().any(|i| matches!(
                    i.operation,
                    Operation::Drop { .. }
                        | Operation::Copy { .. }
                        | Operation::SharedRetain { .. }
                        | Operation::StringClone { .. }
                )));
            }
            crate::llvm::render_verified_program(&program).unwrap();
        }
    }
}

#[test]
fn borrowed_storage_single_generic_and_projection_preserve_delivery_and_source_contracts() {
    for callable in ["view", "wrap"] {
        for (name, text, _) in crate::native_borrow_storage_cases::cases(callable) {
            let program = single(&text).unwrap_or_else(|error| panic!("{name}: {error:?}"));
            assert_storage_contracts(name, &program);
        }
    }
}

#[test]
fn borrowed_storage_unit_generic_and_projection_preserve_delivery_and_source_contracts() {
    for callable in ["view", "wrap"] {
        for (name, text, _) in crate::native_borrow_storage_cases::cases(callable) {
            let program = unit(&text).unwrap_or_else(|error| panic!("{name}: {error:?}"));
            assert_storage_contracts(name, &program);
        }
    }
}

fn assert_storage_contracts(name: &str, program: &Program) {
    verify_program(program).unwrap();
    let module = &program.modules[0];
    let llvm = crate::llvm::render_verified_program(program).unwrap();
    let mut returns = 0;
    for function in &module.functions {
        if function.borrow_return.is_none() {
            continue;
        }
        returns += 1;
        let (source, target) = super::verify_borrow_result::parameter(function).unwrap();
        assert!(
            !function.instructions.iter().any(|instruction| matches!(
                instruction.operation,
                Operation::Drop { .. }
                    | Operation::Copy { .. }
                    | Operation::StringClone { .. }
                    | Operation::SharedRetain { .. }
            )),
            "borrowed callable must not copy or drop its source"
        );
        let block = function
            .blocks
            .iter()
            .find(|block| {
                matches!(
                    block.terminator.as_ref().unwrap().kind,
                    TerminatorKind::BorrowReturn { .. }
                )
            })
            .unwrap();
        let terminator = block.terminator.as_ref().unwrap();
        let TerminatorKind::BorrowReturn { loan } = terminator.kind else {
            unreachable!()
        };
        assert_eq!(
            function.entity(EntityId::Loan(loan)).unwrap().ty,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target
            }
        );
        let llvm_name = format!("f{}.{}", function.id.index(), function.name);
        let header = llvm
            .lines()
            .find(|line| line.starts_with("define internal ptr ") && line.contains(&llvm_name))
            .unwrap();
        let body = llvm
            .split_once(header)
            .unwrap()
            .1
            .split("\n}")
            .next()
            .unwrap();
        assert!(
            !body.contains("ret ptr null"),
            "nullable payload null is not a missing loan"
        );
        if loan == source {
            assert!(body.contains(&format!("ret ptr %l{}", source.index())));
            assert!(
                !body.contains("load "),
                "identity return must return storage, not payload"
            );
        }
        if name == "nullable-storage" {
            assert!(
                !body.contains("load "),
                "nullable forwarding must not unwrap its payload"
            );
        }
        if name == "projected-storage" {
            assert_ne!(
                function
                    .entity(EntityId::Loan(source))
                    .unwrap()
                    .ty
                    .semantic_type(),
                target
            );
            let mut errors = Vec::new();
            super::verify_borrow_result::return_contract(
                function,
                source,
                block.id,
                &terminator.origin,
                &mut errors,
            );
            assert!(
                !errors.is_empty(),
                "source root must not masquerade as field payload"
            );
        }
    }
    assert!(returns > 0);
    for function in &module.functions {
        for instruction in &function.instructions {
            if let Operation::BorrowCall {
                callee,
                arguments,
                source,
            } = &instruction.operation
            {
                let [EntityId::Loan(result)] = instruction.results.as_slice() else {
                    unreachable!()
                };
                let result_ty = function.entity(EntityId::Loan(*result)).unwrap().ty;
                assert!(super::verify_borrow_result::call_contract(
                    module,
                    function,
                    *callee,
                    arguments,
                    *source,
                    &[result_ty]
                ));
                assert!(!super::verify_borrow_result::call_contract(
                    module,
                    function,
                    *callee,
                    arguments,
                    *result,
                    &[result_ty]
                ));
                assert!(!super::verify_borrow_result::call_contract(
                    module,
                    function,
                    *callee,
                    arguments,
                    *source,
                    &[EntityType::Value(result_ty.semantic_type())]
                ));
            }
        }
    }
    if name == "nullable-storage" {
        assert!(
            module
                .functions
                .iter()
                .flat_map(|f| &f.instructions)
                .any(|i| matches!(i.operation, Operation::NullableNull { .. }))
        );
        assert!(
            module
                .functions
                .iter()
                .flat_map(|f| &f.instructions)
                .any(|i| matches!(i.operation, Operation::NullableWrap { .. }))
        );
        assert!(
            module
                .functions
                .iter()
                .filter(|f| f.borrow_return.is_some())
                .all(|f| matches!(
                    module.type_kind(f.return_types[0]),
                    Some(SsaTypeKind::NullableHandle { .. })
                ))
        );
    }
}

pub(super) fn unit(text: &str) -> Result<Program, super::LoweringError> {
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };
    let (provider, entry) = text.split_once("fun entry()").unwrap();
    let mut sources = SourceMap::new();
    let (p, provider) = super::unit_lower_test_support::parsed(
        &mut sources,
        "provider.ko",
        &format!("package p\n{provider}"),
    );
    let (q, consumer) = super::unit_lower_test_support::parsed(
        &mut sources,
        "entry.ko",
        &format!("package q\nimport p.*\nfun entry(){entry}"),
    );
    let inputs = [
        SourceUnitInput::new("root", "p/provider.ko", p, &provider),
        SourceUnitInput::new("root", "q/entry.ko", q, &consumer),
    ];
    let (environment, types) = standard_environments();
    let (names, typed, owned) =
        super::unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
    super::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        super::unit_lower_test_support::declaration(&names, "q", "entry"),
    )
    .map(|(program, _)| program)
}

#[test]
fn safe_member_returns_the_projected_loans_before_dropping_the_temporary_parent() {
    let text = "class User(val score: Int)\nclass Holder(val user: User?)\nclass Outer(val holder: Holder)\nfun make(): Outer = Outer(Holder(User(7)))\nfun entry() { val score = (((make()).holder).user)?.score }";
    for lower in [single, unit] {
        let program = lower(text).unwrap();
        verify_program(&program).unwrap();
        let entry = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".entry."))
            .unwrap();
        let ops = || entry.instructions.iter().map(|i| &i.operation);
        assert_eq!(
            ops()
                .filter(|op| matches!(op, Operation::DirectCall { .. }))
                .count(),
            1
        );
        assert_eq!(
            ops()
                .filter(|op| matches!(op, Operation::Drop { .. }))
                .count(),
            1
        );
        assert_eq!(
            ops()
                .filter(|op| matches!(op, Operation::SharedHeapFieldLoan { .. }))
                .count(),
            3
        );
        let branch = entry
            .blocks
            .iter()
            .find_map(|b| match &b.terminator.as_ref()?.kind {
                TerminatorKind::NullableLoanBranch {
                    when_null,
                    when_non_null,
                    ..
                } => Some((when_null, when_non_null)),
                _ => None,
            })
            .expect("the nullable field stays borrowed");
        let join = |edge: &Edge| {
            let block = entry.block(edge.target).unwrap();
            let TerminatorKind::Branch(next) = &block.terminator.as_ref().unwrap().kind else {
                panic!("both read paths must reach the same cleanup");
            };
            next.target
        };
        assert_eq!(join(branch.0), join(branch.1));
        let cleanup = entry
            .block(join(branch.0))
            .unwrap()
            .instructions
            .iter()
            .map(|id| &entry.instruction(*id).unwrap().operation)
            .collect::<Vec<_>>();
        assert!(
            matches!(
                cleanup.as_slice(),
                [
                    Operation::BorrowEnd { .. },
                    Operation::BorrowEnd { .. },
                    Operation::BorrowEnd { .. },
                    Operation::Drop { .. }
                ]
            ),
            "{cleanup:?}"
        );
    }
}

#[test]
fn nullable_unit_callback_wraps_the_checked_element_before_borrowing() {
    let source =
        "fun entry(xs: List<Unit>, index: Int, visit: (Unit?) -> Unit): Unit { visit(xs[index]) }";
    let lowered = super::integer_range_value_tests::lower_unit_source(source, false)
        .expect("a completed Unit read can initialize a nullable callback argument");
    verify_program(&lowered.program).expect("the wrapper is borrowed only for the call");
    let entry = lowered.program.modules[0].function(lowered.entry).unwrap();
    let mut instructions = entry.instructions.iter();
    assert!(instructions.any(|i| matches!(i.operation, Operation::ContainerElementPlace { .. })));
    let wrap = instructions
        .find(|i| matches!(i.operation, Operation::NullableWrap { .. }))
        .expect("a successful index read must be present");
    assert!(instructions.any(|i| matches!(
        i.operation,
        Operation::RootPlace { owner } if wrap.results == [EntityId::Value(owner)]
    )));
    assert!(instructions.any(|i| matches!(i.operation, Operation::CallableInvokeView { .. })));
    crate::llvm::render_verified_program(&lowered.program).expect("nullable Unit callback LLVM");
}

#[test]
fn borrowed_storage_single_and_unit_ordinary_nullable_comparison_uses_real_presence() {
    let text = "class Token(val n: Int)\nfun consume(own source: Token?) { if (source == null) { println(\"null\") } else { println(\"present\") } }\nfun entry() { val source: Token? = null; consume(source) }";
    for (label, program) in [("single", single(text)), ("unit", unit(text))] {
        let program = program.unwrap_or_else(|error| panic!("{label}: {error:?}"));
        verify_program(&program).unwrap();
        let functions = &program.modules[0].functions;
        assert!(functions.iter().any(|f| {
            f.instructions
                .iter()
                .any(|i| matches!(i.operation, Operation::NullableIsNull { .. }))
                || f.blocks.iter().any(|b| {
                    matches!(
                        b.terminator.as_ref().unwrap().kind,
                        TerminatorKind::NullableBranch { .. }
                    )
                })
        }));
        assert!(functions.iter().any(|f| {
            f.instructions.iter().any(|i| {
                let Operation::Drop { owner } = i.operation else {
                    return false;
                };
                let target = f.entity(EntityId::Value(owner)).unwrap().ty.semantic_type();
                matches!(
                    program.modules[0].type_kind(target),
                    Some(SsaTypeKind::NullableHandle { .. })
                )
            })
        }));
        let llvm = crate::llvm::render_verified_program(&program).unwrap();
        assert!(llvm.contains("icmp eq ptr"));
    }
}

/// Local diagnostic for the exact public BR-04 composition, not a successful
/// native or Project result. Extract the unchanged authored fixture verbatim.
#[test]
fn original_map_field_child_reports_actual_unit_rejection_boundary() {
    diagnose_map_field_binding(map_field_child_source(), true, false, false);
}

/// Same authored owner, Pair constructor, block and consume. Only remove the
/// child binding and print its parent instead, isolating the legacy gate.
#[test]
fn original_map_field_parent_only_reports_actual_unit_boundary() {
    let original = map_field_child_source();
    let child_line = "        borrow val child = parent\n";
    assert_eq!(original.matches(child_line).count(), 1);
    assert_eq!(original.matches("println(child)").count(), 1);
    let control =
        original
            .replacen(child_line, "", 1)
            .replacen("println(child)", "println(parent)", 1);
    diagnose_map_field_binding(&control, false, false, false);
}

fn map_field_child_source() -> &'static str {
    const CLI_CASE: &str = include_str!("../../../lang-cli/tests/project_cli/map_borrow_return.rs");
    CLI_CASE
        .split_once("const FIELD_CHILD: &str = r#\"")
        .expect("the original public fixture")
        .1
        .split_once("\"#;")
        .expect("the entire original authored source")
        .0
}

mod projected_map_field;

fn diagnose_map_field_binding(
    source: &str,
    with_child: bool,
    projected: bool,
    constructor_only: bool,
) {
    use lang_frontend::{
        name_resolution::{SourceUnitInput, SymbolKind},
        ownership_checking::{BorrowBindingStorage, UnitLoanTarget},
        source::SourceMap,
        type_checking::{
            IntrinsicCallable, UnitTypeKind, complete_compilation_unit_types, standard_environments,
        },
    };
    // CLI single and project both use rooted inputs with the real standard Pair.
    // A MemoryDocument cannot take this ordinary rooted support source; do not
    // alter either source or invent an embedded support identity for this test.
    const PAIR_PATH: &str = "koven/core/pair.ko";
    const PAIR: &str = include_str!("../../../lang-std/koven/core/pair.ko");
    let mut sources = SourceMap::new();
    let (source_id, file) =
        super::unit_lower_test_support::parsed(&mut sources, "map-field-child.ko", source);
    let (pair_id, pair) =
        super::unit_lower_test_support::parsed(&mut sources, "koven-std/koven/core/pair.ko", PAIR);
    let inputs = [
        SourceUnitInput::new("single", "map-field-child.ko", source_id, &file),
        SourceUnitInput::new("koven-std", PAIR_PATH, pair_id, &pair),
    ];
    let (mut name_environment, environment) = standard_environments();
    name_environment
        .authorize_pair_source(&sources, pair_id)
        .unwrap();
    let (names, typed, ownership) =
        super::unit_lower_test_support::analyze(&sources, &inputs, &name_environment, &environment);
    let complete =
        complete_compilation_unit_types(&sources, &inputs, &names, &environment, typed.types())
            .expect("strict canonical Pair type admission");
    assert!(complete.is_same_analysis(typed.types()));
    assert_eq!(sources.source_text(source_id), Ok(source));
    assert_eq!(sources.source_text(pair_id), Ok(PAIR));
    let index = names.names().index();
    let user_unit = index
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == source_id)
        .unwrap();
    let pair_declaration =
        super::unit_lower_test_support::declaration(&names, "koven.core", "Pair");
    let standard_pair = index
        .declarations()
        .iter()
        .find(|declaration| declaration.id() == pair_declaration)
        .unwrap();
    assert_eq!(standard_pair.name_span().source_id(), pair_id);
    let construction = typed
        .types()
        .map_constructions()
        .iter()
        .find(|fact| {
            fact.expression().source_unit() == user_unit.id()
                && fact.callable() == IntrinsicCallable::MutableMapOf
        })
        .expect("authored non-empty Map constructor");
    let entry_type = construction.entry_type().expect("checked Pair entry");
    assert!(matches!(typed.types().types().get(entry_type),
        Some(UnitTypeKind::Nominal { declaration, arguments })
            if *declaration == pair_declaration
                && arguments.as_slice() == [construction.key_type(), construction.value_type()]
    ));
    let owned = ownership.ownership();
    let actual = owned.borrow_results();
    let nodes = file.ast().expressions();
    let text_of = |id: lang_frontend::type_checking::UnitExpressionId| {
        assert_eq!(id.source_unit(), user_unit.id());
        sources
            .slice(nodes.get(id.expression()).unwrap().span())
            .unwrap()
    };
    if constructor_only {
        assert!(projected && !with_child && actual.bindings().is_empty());
        projected_map_field::report_constructions(
            &sources,
            &file,
            typed.types(),
            owned,
            user_unit.id(),
        );
    } else {
        let parent = actual
            .bindings()
            .iter()
            .find(|fact| text_of(fact.initializer()) == "table.values.requireValue(key)")
            .expect("actual direct field parent");
        let child = actual.bindings().iter().find(|fact| {
            text_of(fact.initializer()) == if projected { "parent.text" } else { "parent" }
        });
        let parent_loan = parent.source_loan().expect("actual requireValue loan");
        let descriptor = typed
            .types()
            .map_require_value(parent_loan.call())
            .expect("actual Map slot descriptor");
        assert_eq!(descriptor.receiver(), parent_loan.argument());
        assert_eq!(parent.storage(), BorrowBindingStorage::BorrowedStorage);
        if projected {
            let [loan] = owned
                .loans()
                .iter()
                .filter(|loan| {
                    loan.call() == parent_loan.call() && loan.argument() == parent_loan.argument()
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual Map source loan")
            };
            assert_eq!(
                loan.kind(),
                lang_frontend::ownership_checking::LoanKind::Shared
            );
            assert_eq!(loan.target(), parent.origin());
            assert_eq!(
                typed.types().symbol_type(parent.binding()),
                Some(descriptor.value_type())
            );
            eprintln!("diagnostic only: Map descriptor={descriptor:?}; loan={loan:?}");
        }
        if with_child {
            let child = child.expect("actual Shared child");
            assert_eq!(child.storage(), BorrowBindingStorage::BorrowedStorage);
            assert_eq!(child.parent(), Some(parent.binding()));
            assert_eq!(child.origin(), parent.origin());
            assert!(child.source_loan().is_none());
            if projected {
                projected_map_field::assert_child_projection(
                    &file,
                    &names,
                    typed.types(),
                    parent,
                    child,
                    actual.ends(),
                );
            }
        } else {
            assert!(child.is_none());
            assert_eq!(
                actual.bindings().len(),
                1,
                "only the original Map parent binding"
            );
        }
        assert!(
            matches!(parent.origin(), UnitLoanTarget::Place(place) if place.as_field_path().is_some_and(|fields| fields.len() == 1))
        );
        eprintln!(
            "rooted canonical Pair projected={projected} with_child={with_child}: parent={parent:?}; child={child:?}; real loans={:?}; ends={:?}; drops={:?}",
            owned.loans(),
            actual.ends(),
            owned.drops()
        );
    }
    for legacy_gate in [false, true] {
        match crate::ssa::unit_lower::validate_bindings(
            &[&file, &pair],
            &names,
            typed.types(),
            owned,
            legacy_gate,
        ) {
            Ok(()) => eprintln!("actual binding admission legacy_gate={legacy_gate}: Ok"),
            Err(error) if projected => eprintln!(
                "diagnostic only: actual binding admission legacy_gate={legacy_gate}: {error:?}; source slice={:?}",
                error.span.map(|span| sources.slice(span))
            ),
            Err(error) => panic!(
                "actual binding admission legacy_gate={legacy_gate}: {error:?}; source slice={:?}",
                error.span.map(|span| sources.slice(span))
            ),
        }
    }
    let main = index
        .declarations()
        .iter()
        .find(|declaration| {
            declaration.name() == "main"
                && declaration.kind() == SymbolKind::Function
                && declaration.source_unit() == user_unit.id()
        })
        .expect("authored main");
    let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
        super::unit_lower::lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &environment,
            &typed,
            &ownership,
            main.id(),
        )
    });
    if constructor_only {
        eprintln!("diagnostic only: completed actual Refine routes={routes:?}");
    }
    match lowered {
        Ok((program, entry)) => {
            verify_program(&program).unwrap();
            if with_child && !projected {
                let function = program.modules[0].function(entry).unwrap();
                let instructions = &function.instructions;
                let map_slot = instructions
                    .iter()
                    .find(|instruction| {
                        matches!(instruction.operation, Operation::MapRequireValue { .. })
                    })
                    .expect("actual Map slot loan");
                let [EntityId::Loan(parent_loan)] = map_slot.results.as_slice() else {
                    panic!("one Map slot result");
                };
                let child = instructions.iter()
                    .find(|instruction| matches!(instruction.operation, Operation::SharedReborrow { source } if source == *parent_loan))
                    .expect("child reborrows the actual slot");
                let [EntityId::Loan(child_loan)] = child.results.as_slice() else {
                    panic!("one child loan");
                };
                let end = |loan| {
                    instructions.iter().position(|instruction| matches!(instruction.operation, Operation::BorrowEnd { loan: ended } if ended == loan)).expect("actual loan end")
                };
                let consume = instructions
                    .iter()
                    .position(|instruction| {
                        matches!(instruction.operation, Operation::DirectCall { .. })
                            && sources.slice(instruction.origin.span()) == Ok("consumeTable(table)")
                    })
                    .expect("actual later owner consume");
                assert!(end(*child_loan) < end(*parent_loan) && end(*parent_loan) < consume);
            }
            eprintln!(
                "actual original Unit lowering succeeded; no native/Project execution measured"
            );
        }
        Err(error) if projected => eprintln!(
            "diagnostic only: actual projected Unit rejection={error:?}; source slice={:?}; no feature passage",
            error.span.map(|span| sources.slice(span))
        ),
        Err(error) => panic!(
            "actual original Unit rejection={error:?}; source slice={:?}",
            error.span.map(|span| sources.slice(span))
        ),
    }
}
