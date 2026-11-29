//! Kani 有界模型检验 harness：验证 `result_source_kernel` 的准入、形态一致性与声明前沿优先级。

use super::{
    ParameterMode,
    result_source_kernel::{
        CarrierParamModeKind, DeclarationFrontierRejection, carrier_param_mode_allowed,
        carrier_receiver_allowed, carrier_shape_valid, classify_declaration_frontier,
    },
};

fn any_opt_mode() -> Option<ParameterMode> {
    match kani::any::<u8>() {
        0 => None,
        1 => Some(ParameterMode::Value),
        2 => Some(ParameterMode::Borrow),
        _ => Some(ParameterMode::Inout),
    }
}

#[kani::proof]
fn verify_carrier_receiver_and_param_mode_exhaustive() {
    let receiver = any_opt_mode();
    let recv_ok = carrier_receiver_allowed(receiver);
    assert_eq!(recv_ok, receiver == Some(ParameterMode::Borrow));

    let param_kind = if kani::any::<bool>() {
        CarrierParamModeKind::DefaultOrBorrow
    } else {
        CarrierParamModeKind::OwnOrInout
    };
    let param_ok = carrier_param_mode_allowed(param_kind);
    assert_eq!(
        param_ok,
        param_kind == CarrierParamModeKind::DefaultOrBorrow
    );
}

#[kani::proof]
fn verify_carrier_shape_valid_full_u32_domain() {
    let is_carrier: bool = kani::any();
    let res: Option<u32> = if kani::any() { Some(kani::any()) } else { None };
    let src: Option<u32> = if kani::any() { Some(kani::any()) } else { None };

    let valid = carrier_shape_valid(is_carrier, &res, &src);
    if !is_carrier {
        assert!(valid);
    } else {
        match (res, src) {
            (Some(a), Some(b)) => assert_eq!(valid, a == b),
            _ => {
                assert!(!valid);
            }
        }
    }
    // 交换对称性：carrier 形态有效性在 result 与 source 间对称
    assert_eq!(valid, carrier_shape_valid(is_carrier, &src, &res));
}

#[kani::proof]
fn verify_declaration_frontier_precedence_and_monotonicity_exhaustive() {
    let is_fn: bool = kani::any();
    let has_ext: bool = kani::any();
    let is_carrier: bool = kani::any();
    let authorized: bool = kani::any();

    let res = classify_declaration_frontier(is_fn, has_ext, is_carrier, authorized);

    if !is_fn {
        assert_eq!(res, DeclarationFrontierRejection::Allowed);
    } else if has_ext {
        // 扩展接收者拒绝严格优先于未授权 carrier
        assert_eq!(res, DeclarationFrontierRejection::ExtensionReceiver);
    } else if is_carrier && !authorized {
        assert_eq!(
            res,
            DeclarationFrontierRejection::UnauthorizedCarrierProducer
        );
    } else {
        assert_eq!(res, DeclarationFrontierRejection::Allowed);
    }

    // 授权单调性：从 false 升级到 true 永不新增拒绝
    let res_unauth = classify_declaration_frontier(is_fn, has_ext, is_carrier, false);
    let res_auth = classify_declaration_frontier(is_fn, has_ext, is_carrier, true);
    if res_unauth == DeclarationFrontierRejection::Allowed {
        assert_eq!(res_auth, DeclarationFrontierRejection::Allowed);
    }
}
