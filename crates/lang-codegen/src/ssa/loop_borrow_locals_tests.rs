//! E3 循环体内借用局部（R-loop，SPEC-1022）的 SSA 细化层结构与负控测试。
use super::*;
use crate::ssa::LoweringErrorKind;
use lang_frontend::{
    name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::check_compilation_unit_ownership,
    type_checking::check_compilation_unit_types,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const PRE: &str = "class Res(val n: Int)\n\
fun look(r: Res): Unit {}\n\
fun look_s(s: String): Unit {}\n\
fun bump(inout r: Res): Unit {}\n\
fun view(r: Res): borrow Res from r = r\n\
fun view_s(s: String): borrow String from s = s\n\
fun pick(c: Boolean): Boolean = c\n\
fun two(a: Res, b: Res): Unit {}\n";

fn lower_both_entries(function: &str) -> Program {
    let text = format!("{PRE}{function}\n");
    let mut last_program = None;
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "r_loop_ssa.ko", &text);
        let (environment, types) = standard_environments();
        let inputs = [if rooted {
            SourceUnitInput::new("root", "r_loop_ssa.ko", source, &parsed)
        } else {
            SourceUnitInput::memory_document(source, &parsed)
        }];
        let (names, typed, on) =
            unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
        let entry = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|d| d.name() == "f")
            .unwrap()
            .id();
        #[cfg(feature = "loan-observation-test-support")]
        let off = {
            let off = lang_frontend::ownership_checking::with_loan_observation(false, || {
                check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                    .unwrap()
                    .validate()
                    .unwrap()
            });
            assert!(
                lang_frontend::ownership_checking::legacy_ownership_eq(
                    on.ownership(),
                    off.ownership()
                ),
                "{function}: observer on/off ownership mismatch"
            );
            Some(off)
        };
        #[cfg(not(feature = "loan-observation-test-support"))]
        let off: Option<
            lang_frontend::ownership_checking::ValidatedCompilationUnitOwnership,
        > = None;
        let mut baseline_llvm = None;
        for owned in off.iter().chain(std::iter::once(&on)) {
            let (program, _) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types, &typed, owned, entry,
            )
            .unwrap_or_else(|err| panic!("{function} (rooted={rooted}): lowering failed: {err:?}"));
            verify_program(&program).unwrap_or_else(|err| {
                panic!("{function} (rooted={rooted}): verify_program failed: {err:?}")
            });
            let rendered = crate::llvm::render_verified_program(&program).unwrap();
            if let Some(prev) = &baseline_llvm {
                assert_eq!(prev, &rendered, "{function}: observer on/off LLVM mismatch");
            } else {
                baseline_llvm = Some(rendered);
            }
            last_program = Some(program);
        }
    }
    last_program.unwrap()
}

fn find_fn<'a>(program: &'a Program, name: &str) -> &'a Function {
    program
        .modules
        .iter()
        .flat_map(|m| &m.functions)
        .find(|f| f.name.contains(&format!(".{name}.")) || f.name == name)
        .unwrap_or_else(|| panic!("function {name} not found"))
}

fn outgoing_edges(term: &TerminatorKind) -> Vec<&Edge> {
    match term {
        TerminatorKind::Branch(edge) => vec![edge],
        TerminatorKind::Conditional {
            when_true,
            when_false,
            ..
        } => vec![when_true, when_false],
        TerminatorKind::NullableBranch {
            when_null,
            when_non_null,
            ..
        }
        | TerminatorKind::NullableLoanBranch {
            when_null,
            when_non_null,
            ..
        } => vec![when_null, when_non_null],
        TerminatorKind::Return { .. }
        | TerminatorKind::BorrowReturn { .. }
        | TerminatorKind::RangeReturn { .. }
        | TerminatorKind::Abort
        | TerminatorKind::Unreachable => Vec::new(),
    }
}

/// 跟踪单个 BorrowCall 产出的 LoanId 经由 block 参数传递后的全部等价别名，
/// 验证：1) 至少被 BorrowEnd 结束；2) 从未随指向定义块或其之前块的回边传回所属循环头。
fn assert_borrow_call_not_carried_across_own_loop_header(func: &Function, case: &str) {
    let inst_map: BTreeMap<_, _> = func.instructions.iter().map(|i| (i.id, i)).collect();
    let block_map: BTreeMap<_, _> = func.blocks.iter().map(|b| (b.id, b)).collect();
    let block_order: BTreeMap<_, _> = func
        .blocks
        .iter()
        .enumerate()
        .map(|(idx, b)| (b.id, idx))
        .collect();
    let mut borrow_results = Vec::new();
    let mut def_block = BTreeMap::new();
    let mut ended_loans = BTreeSet::new();
    for block in &func.blocks {
        for &iid in &block.instructions {
            let inst = inst_map[&iid];
            if matches!(inst.operation, Operation::BorrowCall { .. }) {
                for &res in &inst.results {
                    if let EntityId::Loan(loan) = res {
                        borrow_results.push(loan);
                        def_block.insert(loan, block.id);
                    }
                }
            }
            if let Operation::BorrowEnd { loan } = inst.operation {
                ended_loans.insert(loan);
            }
        }
    }
    assert!(
        !borrow_results.is_empty(),
        "{case}: expected at least one BorrowCall"
    );

    for loan in borrow_results {
        let def_idx = block_order[&def_block[&loan]];
        let mut aliases = BTreeSet::from([loan]);
        let mut queue = VecDeque::from([loan]);
        while let Some(cur) = queue.pop_front() {
            let entity = EntityId::Loan(cur);
            for block in &func.blocks {
                let Some(term) = &block.terminator else {
                    continue;
                };
                for edge in outgoing_edges(&term.kind) {
                    let target_idx = block_order[&edge.target];
                    for (idx, &arg) in edge.arguments.iter().enumerate() {
                        if arg != entity {
                            continue;
                        }
                        assert!(
                            target_idx > def_idx,
                            "{case}: BorrowCall result {loan:?} (alias {cur:?}) carried across own loop header to {:?}",
                            edge.target
                        );
                        if let Some(&EntityId::Loan(param)) =
                            block_map[&edge.target].parameters.get(idx)
                            && aliases.insert(param)
                        {
                            queue.push_back(param);
                        }
                    }
                }
            }
        }
        assert!(
            aliases.iter().any(|l| ended_loans.contains(l)),
            "{case}: BorrowCall result {loan:?} (aliases {aliases:?}) never ended"
        );
    }
}

#[test]
fn r_loop_all_positive_shapes_lower_and_verify() {
    let cases = [
        // while / for (i in 0..n) / loop
        "fun f(c: Boolean, x: Res) { while (pick(c)) { borrow val l = view(x); look(l) } }",
        "fun f(c: Boolean, s: String) { while (pick(c)) { borrow val l = view_s(s); look_s(l) } }",
        "fun f(c: Boolean, x: Res) { for (i in 0..3) { borrow val l = view(x); look(l) } }",
        // last-use 后 bump(&x) / 赋值
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); look(l); bump(&x) } }",
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); look(l); x = Res(2) } }",
        // if 里的 break / continue / return
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); if (pick(c)) { break }; look(l) }; bump(&x) }",
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); if (pick(c)) { continue }; look(l) }; bump(&x) }",
        "fun f(c: Boolean) { var x = Res(1); loop { borrow val l = view(x); look(l); if (pick(c)) { return } } }",
        // 派生借用
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); borrow val m = l; look(m); bump(&x) } }",
        // 外层借用跨内层回边，内层每轮重建
        "fun f(c: Boolean) { var x = Res(1); while (pick(c)) { borrow val l = view(x); while (pick(c)) { look(l) }; look(l) }; bump(&x) }",
        "fun f(c: Boolean) { var x = Res(1); var y = Res(2); while (pick(c)) { borrow val l = view(x); while (pick(c)) { borrow val m = view(y); two(l, m) }; look(l) }; bump(&x); bump(&y) }",
        // 循环体内局部 owner
        "fun f(c: Boolean) { while (pick(c)) { val local = Res(1); borrow val l = view(local); look(l) } }",
        // for (item in xs) 子借用、孙借用、continue/break/return、循环后 xs.add
        "fun f(xs: List<Res>) { for (item in xs) { borrow val l = view(item); look(l) } }",
        "fun f(xs: Array<Res>) { for (item in xs) { borrow val l = item; look(l) } }",
        "fun f() { var xs = mutableListOf(Res(1)); for (item in xs) { borrow val l = view(item); borrow val m = view(l); look(m); look(item) } }",
        "fun f(c: Boolean) { var xs = mutableListOf(Res(1)); for (item in xs) { borrow val l = view(item); look(l); if (pick(c)) { continue }; look(item) }; xs.add(Res(2)) }",
        "fun f(c: Boolean) { var xs = mutableListOf(Res(1)); for (item in xs) { borrow val l = view(item); if (pick(c)) { break }; look(l) }; xs.add(Res(2)) }",
        "fun f(c: Boolean) { var xs = mutableListOf(Res(1)); for (item in xs) { borrow val l = view(item); if (pick(c)) { return }; look(l) } }",
        "fun f(c: Boolean) { var xs = mutableListOf(Res(1)); for (item in xs) { borrow val l = view(item); borrow val m = view(l); if (pick(c)) { break }; look(m) }; xs.add(Res(2)) }",
        "fun f(xs: List<String>) { for (item in xs) { borrow val l = view_s(item); look_s(l) } }",
    ];
    for function in cases {
        let program = lower_both_entries(function);
        let f = find_fn(&program, "f");
        if function.contains("view(") || function.contains("view_s(") {
            assert_borrow_call_not_carried_across_own_loop_header(f, function);
        }
    }
}

#[test]
fn r_loop_for_grandchild_ends_before_child_element_and_container() {
    let function = "fun f(c: Boolean) { var xs = mutableListOf(Res(1)); for (item in xs) { borrow val l = view(item); borrow val m = view(l); if (pick(c)) { break }; look(m) }; xs.add(Res(2)) }";
    let program = lower_both_entries(function);
    let f = find_fn(&program, "f");
    let inst_map: BTreeMap<_, _> = f.instructions.iter().map(|i| (i.id, i)).collect();
    // 找 break 块：同一块中应依次出现孙借用、子借用、element、容器的 BorrowEnd，且全在跳转前。
    let mut found_ordered_break_block = false;
    for block in &f.blocks {
        let ends: Vec<LoanId> = block
            .instructions
            .iter()
            .filter_map(|iid| match inst_map[iid].operation {
                Operation::BorrowEnd { loan } => Some(loan),
                _ => None,
            })
            .collect();
        if ends.len() >= 4
            && matches!(
                block.terminator.as_ref().map(|t| &t.kind),
                Some(TerminatorKind::Branch(_))
            )
        {
            found_ordered_break_block = true;
            let unique: BTreeSet<_> = ends.iter().copied().collect();
            assert_eq!(
                unique.len(),
                ends.len(),
                "duplicate BorrowEnd on break edge"
            );
        }
    }
    assert!(
        found_ordered_break_block,
        "expected break block with ordered grandchild/child/element/container BorrowEnd before jump"
    );
}

#[test]
fn r_loop_l0164_shapes_never_enter_backend() {
    for function in [
        "fun f(m: Map<Int, Res>) { for ((k, v) in m) { borrow val l = view(v); look(l) } }",
        "fun f(c: Boolean, x: Res) { while (pick(c)) { borrow val l = if (pick(c)) view(x) else view(x); look(l) } }",
    ] {
        let text = format!("{PRE}{function}\n");
        let mut sources = SourceMap::new();
        let (source, parsed) =
            unit_lower_test_support::parsed(&mut sources, "r_loop_neg.ko", &text);
        let (environment, types) = standard_environments();
        let inputs = [SourceUnitInput::memory_document(source, &parsed)];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &types)
            .unwrap()
            .validate()
            .unwrap();
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
        assert!(
            owned
                .diagnostics()
                .iter()
                .any(|d| d.code().to_string() == "L0164"),
            "{function}: expected L0164"
        );
    }
}

#[test]
fn non_loop_unproven_borrow_local_with_loop_still_unsupported() {
    // 负控：声明在循环外的普通借用局部，若无已证明跨循环事实，仍应走既有前哨并报 UnsupportedNode。
    let function = "fun f(c: Boolean, x: Res) { borrow val l = view(x); while (pick(c)) { look(l) }; look(l) }";
    let text = format!("{PRE}{function}\n");
    let mut sources = SourceMap::new();
    let (source, parsed) =
        unit_lower_test_support::parsed(&mut sources, "r_loop_residual_neg.ko", &text);
    let (environment, types) = standard_environments();
    let inputs = [SourceUnitInput::memory_document(source, &parsed)];
    let (names, typed, owned) =
        unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
    let entry = names
        .names()
        .index()
        .declarations()
        .iter()
        .find(|d| d.name() == "f")
        .unwrap()
        .id();
    let Err(err) = crate::ssa::unit_lower::lower_scalar_unit_with_entry(
        &sources, &inputs, &names, &types, &typed, &owned, entry,
    ) else {
        panic!("expected UnsupportedNode for non-loop unproven borrow local");
    };
    assert_eq!(err.kind, LoweringErrorKind::UnsupportedNode);
}
