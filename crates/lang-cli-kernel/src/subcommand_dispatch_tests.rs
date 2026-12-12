use crate::subcommand_dispatch::{SubcommandRoute, classify_subcommand};

#[test]
fn subcommand_dispatch_routes_core_and_help() {
    assert_eq!(classify_subcommand(Some("test")), SubcommandRoute::Test);
    assert_eq!(classify_subcommand(None), SubcommandRoute::Missing);
    assert_eq!(classify_subcommand(Some("-h")), SubcommandRoute::Help);
    assert_eq!(classify_subcommand(Some("build")), SubcommandRoute::Build);
    assert_eq!(
        classify_subcommand(Some("experimental-d10-object")),
        SubcommandRoute::Unknown
    );
}
