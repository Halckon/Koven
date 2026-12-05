use crate::subcommand_dispatch::{SubcommandRoute, classify_subcommand};

#[kani::proof]
#[kani::unwind(32)]
fn verify_cli_subcommand_missing_and_help_exhaustive() {
    let exp: bool = kani::any();
    assert_eq!(classify_subcommand(None, exp), SubcommandRoute::Missing);
    assert_eq!(
        classify_subcommand(Some("help"), exp),
        SubcommandRoute::Help
    );
    assert_eq!(
        classify_subcommand(Some("--help"), exp),
        SubcommandRoute::Help
    );
    assert_eq!(classify_subcommand(Some("-h"), exp), SubcommandRoute::Help);
}

#[kani::proof]
#[kani::unwind(32)]
fn verify_cli_subcommand_experimental_feature_gate_exhaustive() {
    let exp: bool = kani::any();
    let r1 = classify_subcommand(Some("experimental-d10-object"), exp);
    let r2 = classify_subcommand(Some("experimental-d10-split-object"), exp);
    if exp {
        assert_eq!(r1, SubcommandRoute::ExperimentalD10Object);
        assert_eq!(r2, SubcommandRoute::ExperimentalD10SplitObject);
    } else {
        assert_eq!(r1, SubcommandRoute::Unknown);
        assert_eq!(r2, SubcommandRoute::Unknown);
    }
}

#[kani::proof]
#[kani::unwind(32)]
fn verify_cli_subcommand_core_commands_independent_of_feature() {
    let cmds = ["source-set", "doc", "format", "check", "build", "run"];
    let idx: usize = kani::any();
    kani::assume(idx < cmds.len());
    let c = cmds[idx];
    assert_eq!(
        classify_subcommand(Some(c), false),
        classify_subcommand(Some(c), true)
    );
    assert_ne!(
        classify_subcommand(Some(c), false),
        SubcommandRoute::Unknown
    );
}
