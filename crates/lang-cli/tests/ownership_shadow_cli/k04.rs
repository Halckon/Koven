//! SPEC-1441、SPEC-1457：按 K04 离线轨迹核对原生实例顺序，consume 先打印标记再析构实参。

#[path = "../../../../scripts/loan_kernel/phase2_replay/tests/k04_cases/input.rs"]
mod input;

use super::TestDirectory;
use input::{OVERWRITE, REINIT, branch, deliver_at_join};

#[test]
fn reinitialized_instances_follow_the_selected_arm_and_exit() {
    check_paths(|source| source);
}

#[test]
fn when_replacements_follow_the_selected_arm_and_exit() {
    check_paths(|source| input::as_when(&source));
}

fn check_paths(transform: impl Fn(String) -> String) {
    let directory = TestDirectory::create();
    let overwrite = "old\njoin\nsibling\noverwritten\n";
    let reinit = "consume\nold\njoin\nsibling\nreinitialized\n";
    for (source, yes, no) in [
        (branch(None), overwrite, reinit),
        (
            branch(Some(OVERWRITE)),
            "old\nsibling\noverwritten\n",
            reinit,
        ),
        (
            branch(Some(REINIT)),
            overwrite,
            "consume\nold\nsibling\nreinitialized\n",
        ),
        (
            deliver_at_join(),
            "old\nconsume\noverwritten\nsibling\n",
            "consume\nold\nconsume\nreinitialized\nsibling\n",
        ),
    ] {
        directory.assert_native(&transform(source), &format!("true\n{yes}false\n{no}"));
    }
}
