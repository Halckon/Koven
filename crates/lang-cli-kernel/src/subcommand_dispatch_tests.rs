use crate::subcommand_dispatch::{SubcommandRoute, classify_subcommand};

#[test]
fn subcommand_dispatch_routes_core_help_and_experimental() {
    assert_eq!(classify_subcommand(None, false), SubcommandRoute::Missing);
    assert_eq!(
        classify_subcommand(Some("-h"), false),
        SubcommandRoute::Help
    );
    assert_eq!(
        classify_subcommand(Some("build"), false),
        SubcommandRoute::Build
    );
    assert_eq!(
        classify_subcommand(Some("experimental-d10-object"), false),
        SubcommandRoute::Unknown
    );
    assert_eq!(
        classify_subcommand(Some("experimental-d10-object"), true),
        SubcommandRoute::ExperimentalD10Object
    );
    assert_eq!(
        classify_subcommand(Some("experimental-d10-split-object"), true),
        SubcommandRoute::ExperimentalD10SplitObject
    );
}
