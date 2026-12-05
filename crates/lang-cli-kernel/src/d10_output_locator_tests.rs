use crate::d10_output_locator::{
    D10OutputInitialCheck, D10OutputResolvedCheck, classify_d10_output_initial,
    classify_d10_output_resolved,
};

#[test]
fn d10_output_locator_precedence() {
    assert_eq!(
        classify_d10_output_initial(true, true, true),
        D10OutputInitialCheck::AlreadyExists
    );
    assert_eq!(
        classify_d10_output_initial(false, false, true),
        D10OutputInitialCheck::InspectError
    );
    assert_eq!(
        classify_d10_output_initial(false, true, false),
        D10OutputInitialCheck::MissingNormalFilename
    );
    assert_eq!(
        classify_d10_output_initial(false, true, true),
        D10OutputInitialCheck::ProceedToParent
    );

    assert_eq!(
        classify_d10_output_resolved(false, true, true, true),
        D10OutputResolvedCheck::ParentNotDir
    );
    assert_eq!(
        classify_d10_output_resolved(true, true, true, true),
        D10OutputResolvedCheck::OverlapsSource
    );
    assert_eq!(
        classify_d10_output_resolved(true, false, true, true),
        D10OutputResolvedCheck::AlreadyExists
    );
    assert_eq!(
        classify_d10_output_resolved(true, false, false, false),
        D10OutputResolvedCheck::InspectError
    );
    assert_eq!(
        classify_d10_output_resolved(true, false, false, true),
        D10OutputResolvedCheck::Ok
    );
}
