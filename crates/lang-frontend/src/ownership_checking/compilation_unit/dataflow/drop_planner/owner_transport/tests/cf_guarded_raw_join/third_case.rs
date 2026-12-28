//! Distinct source-authored second claimant of the same guarded-third contract.
pub(super) fn duplicate_candidate(source: &str) -> String {
    let alternate = source
        .split_once("\nfun work(")
        .unwrap()
        .1
        .split_once("\nfun main")
        .unwrap()
        .0
        .replace("enabled", "againEnabled")
        .replace("takeFirst", "againTake");
    format!("{source}\nfun workAgain({alternate}\n")
}
