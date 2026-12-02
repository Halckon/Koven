//! Native mixed borrow coverage, using the parent module fixtures.
use super::*;

#[test]
fn ordinary_mixed_borrow_and_range_arguments_release_original_native_pointers() {
    let source = PAIRED_RANGE_RETURN_PROGRAM
        .replace(
            "fun paired(a: View<Int>, b: View<Int>, own flag: Int): Unit {}",
            r#"fun paired(a: List<Int>, b: View<Int>, own flag: Int): Unit {
                if (flag == 1) {
                    if (a[0] == 7) { println("left-seven") }
                    for (item in b) { if (item == 17) { println("right-seventeen") } }
                }
            }"#,
        )
        .replace("paired(take(id(xs), n),", "paired(id(xs),")
        .replace(
            "fun consume(own xs: List<Int>): Unit {}",
            r#"fun consume(own xs: List<Int>): Unit {
                if (xs.size == 2) { println("left moved") }
                else if (xs.size == 3) { println("right moved") }
                else { println("unexpected List") }
            }"#,
        )
        .replace("listOf(17, 23)", "listOf(17, 23, 29)")
        .replace(
            "fun main(): Unit { run(true); run(false) }",
            r#"fun main(): Unit {
                run(true); println("early returned")
                run(false); println("normal returned")
            }"#,
        );
    let (program, entry) =
        crate::ssa::range_lowering_tests::unit_with_provider_order(&source, "", false);
    let module = program.module(entry.module()).unwrap();
    let main = module.function(entry).unwrap();
    let invocations = main
        .instructions
        .iter()
        .filter_map(|instruction| match instruction.operation {
            Operation::DirectCall { callee, .. }
                if module.function(callee).unwrap().name.contains("run") =>
            {
                Some(callee)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [early, normal] = invocations.as_slice() else {
        panic!("two actual launches")
    };
    assert_eq!(early, normal);
    let run = module.function(*early).unwrap();
    let formations = run
        .instructions
        .iter()
        .filter_map(|instruction| match &instruction.operation {
            Operation::ContainerConstruct { elements, .. } => Some(elements.len()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        formations,
        [2, 3],
        "actual left/right List formations ground allocation ordinals"
    );
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    let output = run_counted_allocations_in_order(&llvm, &[1, 0, 2, 3]);
    assert_success(
        &output,
        b"early returned\nleft-seven\nright-seventeen\nleft moved\nright moved\nnormal returned\n",
    );
}
