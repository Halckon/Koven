pub(super) fn record_completed_legacy(
    explicit_compatibility: bool,
    function: &crate::ssa::model::Function,
) {
    #[cfg(feature = "project-route-observation-test-support")]
    super::super::generated_source_identity::project::legacy(function, explicit_compatibility);
    #[cfg(test)]
    super::super::compatibility_census::completed(
        if explicit_compatibility {
            "compatibility"
        } else {
            "legacy-no-refine-entry"
        },
        function,
    );
}
