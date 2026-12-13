use crate::subcommand_dispatch::{SubcommandRoute, classify_subcommand};

#[kani::proof]
#[kani::unwind(32)]
fn verify_cli_subcommand_missing_and_help_exhaustive() {
    assert_eq!(classify_subcommand(None), SubcommandRoute::Missing);
    assert_eq!(classify_subcommand(Some("help")), SubcommandRoute::Help);
    assert_eq!(classify_subcommand(Some("--help")), SubcommandRoute::Help);
    assert_eq!(classify_subcommand(Some("-h")), SubcommandRoute::Help);
}

#[kani::proof]
#[kani::unwind(32)]
fn verify_cli_subcommand_core_commands_routed() {
    assert_eq!(classify_subcommand(Some("test")), SubcommandRoute::Test);
    let cmds = [
        "source-set",
        "doc",
        "format",
        "check",
        "build",
        "run",
        "test",
    ];
    let idx: usize = kani::any();
    kani::assume(idx < cmds.len());
    assert_ne!(
        classify_subcommand(Some(cmds[idx])),
        SubcommandRoute::Unknown
    );
}
