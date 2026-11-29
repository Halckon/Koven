use super::{
    ParameterMode,
    result_source_kernel::{
        CarrierParamModeKind, DeclarationFrontierRejection, carrier_param_mode_allowed,
        carrier_receiver_allowed, carrier_shape_valid, classify_declaration_frontier,
    },
};

#[test]
fn carrier_receiver_param_and_shape_enforce_exact_contracts() {
    assert!(carrier_receiver_allowed(Some(ParameterMode::Borrow)));
    assert!(!carrier_receiver_allowed(Some(ParameterMode::Value)));
    assert!(!carrier_receiver_allowed(Some(ParameterMode::Inout)));
    assert!(!carrier_receiver_allowed(None));

    assert!(carrier_param_mode_allowed(
        CarrierParamModeKind::DefaultOrBorrow
    ));
    assert!(!carrier_param_mode_allowed(
        CarrierParamModeKind::OwnOrInout
    ));

    assert!(carrier_shape_valid::<u32>(false, &None, &Some(1)));
    assert!(carrier_shape_valid(true, &Some(7u32), &Some(7u32)));
    assert!(!carrier_shape_valid(true, &Some(7u32), &Some(8u32)));
    assert!(!carrier_shape_valid::<u32>(true, &None, &None));
}

#[test]
fn declaration_frontier_prioritizes_extension_receiver_over_unauthorized_carrier() {
    assert_eq!(
        classify_declaration_frontier(false, true, true, false),
        DeclarationFrontierRejection::Allowed
    );
    assert_eq!(
        classify_declaration_frontier(true, true, true, false),
        DeclarationFrontierRejection::ExtensionReceiver
    );
    assert_eq!(
        classify_declaration_frontier(true, false, true, false),
        DeclarationFrontierRejection::UnauthorizedCarrierProducer
    );
    assert_eq!(
        classify_declaration_frontier(true, false, true, true),
        DeclarationFrontierRejection::Allowed
    );
}
