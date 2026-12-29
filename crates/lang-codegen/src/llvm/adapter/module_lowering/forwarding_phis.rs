//! Fold redundant value transfers only after verifying the full SSA edge mapping.
use inkwell::values::{BasicValue, PhiValue};

use super::{LlvmAdapterError, LlvmModule};

/// At -O0 forwarding aggregates and counters through each branch costs stack copies.
/// Require one identical upstream PHI on every edge. Never fold address or loan PHIs.
pub(super) fn fold(module: &LlvmModule<'_>) -> Result<(), LlvmAdapterError> {
    for block in module
        .get_functions()
        .flat_map(|f| f.get_basic_block_iter())
    {
        for instruction in block.get_instructions() {
            let Ok(phi) = PhiValue::try_from(instruction) else {
                break;
            };
            let mut inputs = phi.get_incomings();
            let Some((first, _)) = inputs.next() else {
                continue;
            };
            if (first.is_struct_value() || first.is_int_value())
                && let Some(source) = first.as_instruction_value()
                && let Ok(upstream) = PhiValue::try_from(source)
                && upstream != phi
                && inputs.all(|(value, _)| value == first)
            {
                phi.replace_all_uses_with(&upstream);
                instruction.erase_from_basic_block();
            }
        }
    }
    module
        .verify()
        .map_err(|err| LlvmAdapterError::Verify(err.to_string()))
}

#[test]
fn indexed_map_elvis_does_not_duplicate_live_collections_across_both_arms() {
    use super::{Context, NativeEntryPlan, lower_verified_module, native_target_machine};
    use crate::native_tests::boxed_enum_tests::unit_source::UnitSource;

    let source = UnitSource::analyze(
        "map-lookup.ko",
        r#"
fun f(own ids: Map<String, Int>, own words: List<String>): Int {
    var sum = 0
    var i = 0
    while (i < 4) {
        val n = ids[words[i % 2]] ?: 0
        sum = sum + n
        i = i + 1
    }
    return sum
}
fun entry() {
    val result = f(mapOf<String, Int>(), listOf("a", "b"))
    println("${result}")
}
"#,
    )
    .expect("frontend analysis");
    source.assert_frontend_clean();
    let entry = source.declaration(
        "entry",
        lang_frontend::name_resolution::SymbolKind::Function,
    );
    let (program, function) = source.lower_entry(entry).expect("indexed Map query");
    let (triple, machine) = native_target_machine().expect("native target");
    let context = Context::create();
    let module = lower_verified_module(
        &context,
        &program,
        Some(NativeEntryPlan::NoArguments { function }),
        None,
        Some(source.sources()),
        &triple,
        &machine,
    )
    .expect("the loop has verified LLVM");
    fold(&module).expect("the folded loop has verified LLVM");
    let ir = module.print_to_string().to_string();
    assert!(ir.contains(r#"!DILocalVariable(name: "sum","#), "{ir}");
    // The counter and sum retain their distinct backedges, and the lookup
    // still selects between the payload and the missing-key fallback.
    let integer_joins = ir
        .lines()
        .filter(|line| line.contains(" = phi i32 ") && line.matches("%bb").count() == 2)
        .count();
    assert_eq!(integer_joins, 3);
    // The loop header carries the owners. Neither Elvis arm replaces them.
    for owner in ["%koven.map.", "%koven.container."] {
        let pattern = format!(" = phi {owner}");
        let phis = ir
            .lines()
            .filter(|line| line.contains(&pattern))
            .collect::<Vec<_>>();
        assert_eq!(
            phis.len(),
            1,
            "expected one loop header for {owner}: {phis:?}"
        );
        assert!(phis[0].contains(" ], [ "), "loop backedge is still present");
    }
}

#[test]
fn a_branch_that_rebinds_an_aggregate_keeps_its_join() {
    use inkwell::{context::Context, memory_buffer::MemoryBuffer};

    let context = Context::create();
    let ir = br#"
        %Owner = type { ptr, i64 }
        define %Owner @pick(i1 %flag, %Owner %initial, %Owner %replacement) {
        entry:
          br label %start
        start:
          %old = phi %Owner [ %initial, %entry ]
          br i1 %flag, label %keep, label %replace
        keep:
          %forwarded = phi %Owner [ %old, %start ]
          br label %join
        replace:
          br label %join
        join:
          %result = phi %Owner [ %forwarded, %keep ], [ %replacement, %replace ]
          ret %Owner %result
        }
    "#;
    let module = context
        .create_module_from_ir(MemoryBuffer::create_from_memory_range_copy(ir, "owner"))
        .expect("parse owner selection");
    module.verify().expect("valid input");
    fold(&module).expect("valid folded selection");
    let result = module.print_to_string().to_string();
    assert!(result.contains("phi %Owner [ %old, %keep ], [ %replacement, %replace ]"));
}
