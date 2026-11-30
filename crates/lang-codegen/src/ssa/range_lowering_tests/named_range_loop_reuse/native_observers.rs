use super::*;

pub(super) fn add_native_transfer_observation(
    llvm: &mut String,
    function: &crate::ssa::model::Function,
    source: &str,
    watch: NativeLoopWatch,
) {
    use crate::ssa::model::{Operation, TerminatorKind};
    let returning = watch.token == "return";
    let caller = if returning { "fun scan" } else { "fun main" };
    let expected_offset = source.find(watch.token).unwrap() - source.find(caller).unwrap();
    let matching = function
        .blocks
        .iter()
        .filter(|block| {
            let Some(term) = &block.terminator else {
                return false;
            };
            let span = term.origin.span();
            (if returning {
                matches!(term.kind, TerminatorKind::Return { .. })
            } else {
                matches!(term.kind, TerminatorKind::Branch(_))
            }) && span.end() - span.start() == watch.token.len()
                && span.start().checked_sub(function.origin.span().start()) == Some(expected_offset)
        })
        .collect::<Vec<_>>();
    let [transfer] = matching.as_slice() else {
        panic!("one exact source-anchored transfer branch");
    };
    add_native_loop_callback(
        llvm,
        function,
        transfer.id.index(),
        "observe_native_transfer",
        if returning { "\n  ret " } else { "\n  br " },
    );
    if watch.elements.is_some() {
        let element_blocks = function
            .blocks
            .iter()
            .filter(|block| {
                block.instructions.iter().any(|id| {
                    matches!(
                        function.instructions[id.index()].operation,
                        Operation::RangeElementPlace { .. }
                    )
                })
            })
            .collect::<Vec<_>>();
        let [elements] = element_blocks.as_slice() else {
            panic!("one exact actual Range element block");
        };
        assert_ne!(transfer.id, elements.id);
        add_native_loop_callback(
            llvm,
            function,
            elements.id.index(),
            "observe_native_element",
            "\n  br ",
        );
    }
}

fn add_native_loop_callback(
    llvm: &mut String,
    function: &crate::ssa::model::Function,
    block: usize,
    callback: &str,
    terminator: &str,
) {
    let symbol = format!("f{}.{}", function.id.index(), function.name);
    let definition = llvm
        .lines()
        .find(|line| {
            line.starts_with("define ")
                && (line.contains(&format!("@{symbol}("))
                    || line.contains(&format!("@\"{symbol}\"(")))
        })
        .expect("real lowered entry function definition");
    let start = llvm.find(definition).unwrap();
    let end = start + llvm[start..].find("\n}").unwrap();
    let label = format!("\nbb{block}:");
    let selected = start
        + llvm[start..end]
            .find(&label)
            .expect("real native iteration block");
    let next_block = llvm[selected + 1..end]
        .find("\nbb")
        .map_or(end, |i| selected + 1 + i);
    let block_text = &llvm[selected..next_block];
    let statement = block_text.find(terminator).expect("real native terminator");
    // Observe after transported LLVM phi values and the real edge cleanup.
    llvm.insert_str(
        selected + statement + 1,
        &format!("  call void @{callback}()\n"),
    );
    llvm.push_str(&format!("\ndeclare void @{callback}()\n"));
}
