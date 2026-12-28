//! SPEC-1445：一次原生运行覆盖所有合法三步序列，按实例核对交付、覆盖和退出时的析构。
#[path = "../../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/sequence.rs"]
mod sequence;

use super::TestDirectory;
use std::{collections::BTreeSet, fmt::Write};

#[test]
fn accepted_sequences_drop_each_constructed_instance_in_order() {
    assert_native_order(sequence::cases(), 64, 46);
}

#[test]
fn relocating_a_handle_preserves_the_original_instance() {
    assert_native_order(sequence::relocations(), 7, 7);
}

fn assert_native_order(cases: impl Iterator<Item = sequence::Case>, total: usize, runnable: usize) {
    let mut names = BTreeSet::new();
    let mut accepted = 0;
    let mut source = sequence::PRELUDE.to_owned();
    let mut main = String::from("fun main(): Unit {\n");
    let mut expected = String::new();
    for case in cases {
        assert!(names.insert(case.name.clone()), "duplicate {}", case.name);
        let Some(drops) = case.drops else {
            continue;
        };
        accepted += 1;
        source.push_str(&case.function);
        writeln!(main, "    println(\"{0}\")\n    {0}()", case.name).unwrap();
        writeln!(expected, "{}", case.name).unwrap();
        for id in drops {
            writeln!(expected, "{id}").unwrap();
        }
    }
    assert_eq!((names.len(), accepted), (total, runnable));
    source.push_str(&main);
    source.push_str("}\n");
    TestDirectory::create().assert_native(&source, &expected);
}
