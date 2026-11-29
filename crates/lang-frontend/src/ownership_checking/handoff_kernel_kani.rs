//! Kani 有界模型检验 harness：验证 `handoff_kernel` 的错误优先级、完备性与单调性。

use super::{
    OwnedCompilationUnitViewError,
    handoff_kernel::{validate_owned_handoff_gate, validate_source_analysis_gate},
};

#[kani::proof]
fn verify_source_analysis_gate_precedence_and_exactness_exhaustive() {
    let rebuilt_ok: bool = kani::any();
    let idx_match: bool = kani::any();
    let sig_ok: bool = kani::any();

    let res = validate_source_analysis_gate(rebuilt_ok, idx_match, sig_ok);
    if !rebuilt_ok {
        assert_eq!(res, Err(OwnedCompilationUnitViewError::MismatchedSource));
    } else if !idx_match || !sig_ok {
        assert_eq!(res, Err(OwnedCompilationUnitViewError::MismatchedAnalysis));
    } else {
        assert_eq!(res, Ok(()));
    }
}

#[kani::proof]
fn verify_owned_handoff_gate_composition_and_error_preservation_exhaustive() {
    let rebuilt_ok: bool = kani::any();
    let idx_match: bool = kani::any();
    let sig_ok: bool = kani::any();
    let own_ok: bool = kani::any();

    let src_gate = validate_source_analysis_gate(rebuilt_ok, idx_match, sig_ok);
    let final_res = validate_owned_handoff_gate(src_gate, own_ok);

    // 精确放行条件：四项身份校验全部通过
    assert_eq!(
        final_res.is_ok(),
        rebuilt_ok && idx_match && sig_ok && own_ok
    );

    // 错误优先级：MismatchedSource 绝不会被 MismatchedAnalysis 覆盖
    if !rebuilt_ok {
        assert_eq!(
            final_res,
            Err(OwnedCompilationUnitViewError::MismatchedSource)
        );
    } else if !(idx_match && sig_ok && own_ok) {
        assert_eq!(
            final_res,
            Err(OwnedCompilationUnitViewError::MismatchedAnalysis)
        );
    }
}

#[kani::proof]
fn verify_owned_handoff_gate_short_circuit_equivalence_exhaustive() {
    let rebuilt_ok: bool = kani::any();
    let idx_match: bool = kani::any();
    let sig_ok: bool = kani::any();
    let own_ok: bool = kani::any();

    // 验证短路求值写法与非短路传入在语义上完全等价
    let direct_src = validate_source_analysis_gate(rebuilt_ok, idx_match, sig_ok);
    let sc_src = validate_source_analysis_gate(
        rebuilt_ok,
        rebuilt_ok && idx_match,
        rebuilt_ok && idx_match && sig_ok,
    );
    assert_eq!(direct_src, sc_src);

    let direct_final = validate_owned_handoff_gate(direct_src, own_ok);
    let sc_final = validate_owned_handoff_gate(sc_src, sc_src.is_ok() && own_ok);
    assert_eq!(direct_final, sc_final);
}
