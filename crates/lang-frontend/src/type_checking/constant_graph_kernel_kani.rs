//! Kani 有界模型检验 harness：验证 `constant_graph_kernel` 的短路自环检测与 SCC 过滤规则。

use super::constant_graph_kernel::{has_self_loop, should_emit_scc_component_by};

#[kani::proof]
#[kani::unwind(10)]
fn verify_has_self_loop_exact_and_append_homomorphism_len_6() {
    let root: usize = kani::any();
    let left_len: usize = kani::any();
    let right_len: usize = kani::any();
    kani::assume(left_len <= 3 && right_len <= 3);

    let total = left_len + right_len;
    let mut combined = [0usize; 6];
    let mut i = 0;
    while i < total {
        combined[i] = kani::any();
        i += 1;
    }

    let left_has = has_self_loop(root, &combined[..left_len]);
    let right_has = has_self_loop(root, &combined[left_len..total]);
    let all_has = has_self_loop(root, &combined[..total]);
    assert_eq!(all_has, left_has || right_has);

    let mut ref_found = false;
    let mut j = 0;
    while j < total {
        if combined[j] == root {
            ref_found = true;
        }
        j += 1;
    }
    assert_eq!(all_has, ref_found);
}

#[kani::proof]
fn verify_should_emit_scc_component_short_circuit_full_usize_domain() {
    let include_acyclic: bool = kani::any();
    let component_len: usize = kani::any();
    let self_loop: bool = kani::any();

    let mut invoked = false;
    let emit = should_emit_scc_component_by(include_acyclic, component_len, || {
        invoked = true;
        self_loop
    });

    let expected = include_acyclic || component_len > 1 || self_loop;
    assert_eq!(emit, expected);

    // 严格短路：仅当 !include_acyclic && component_len <= 1 时才调用自环检测回调
    assert_eq!(invoked, !include_acyclic && component_len <= 1);
}

#[kani::proof]
fn verify_should_emit_scc_component_monotonicity_full_usize_domain() {
    let len: usize = kani::any();
    let self_loop: bool = kani::any();

    let cyclic_only = should_emit_scc_component_by(false, len, || self_loop);
    let all_scc = should_emit_scc_component_by(true, len, || self_loop);

    // include_acyclic = true 恒输出（包含全部 cyclic 分量）
    assert!(all_scc);
    if cyclic_only {
        assert!(all_scc);
    }
    // 任意 len >= 2 的分量恒为循环分量（无论是否自环）
    if len > 1 {
        assert!(cyclic_only);
    }
    // 单节点分量（len <= 1）输出当且仅当存在自环
    if len <= 1 {
        assert_eq!(cyclic_only, self_loop);
    }
}
