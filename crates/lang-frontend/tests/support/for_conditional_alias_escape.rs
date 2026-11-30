//! The same immutable flag may govern a closure write and loop entry.
use super::borrow_rejection_unit;
use lang_frontend::{diagnostic::DiagnosticDetail, type_checking::standard_environments};

#[test]
fn conditional_list_entry_correlates_with_opaque_callable_write() {
    let mut failures = Vec::new();
    for (label, sequence, body, reject) in [
        (
            "retains_borrow",
            "if (replace) listOf(1) else listOf<Int>()",
            "optional = null; break",
            true,
        ),
        (
            "safe_zero_path",
            "if (replace) listOf<Int>() else listOf(1)",
            "optional = null; break",
            false,
        ),
        (
            "independent_flag",
            "if (other) listOf<Int>() else listOf(1)",
            "optional = null; break",
            true,
        ),
        (
            "retains_on_entered_edge",
            "if (replace) listOf<Int>() else listOf(1)",
            "break",
            true,
        ),
    ] {
        let text = format!(
            "fun read(xs: List<Int>) {{}}\n\
             fun make(): () -> Unit {{ return ({{}}) }}\n\
             fun run(own xs: List<Int>, choose: Boolean, replace: Boolean, other: Boolean): () -> Unit {{\n\
                 val f: () -> Unit = {{ read(xs) }}\n\
                 var optional = if (choose) f else null\n\
                 if (replace) {{ optional = make() }}\n\
                 for (_ in {sequence}) {{ {body} }}\n\
                 return optional!!\n\
             }}"
        );
        for rooted in [false, true] {
            let (sources, owned) = borrow_rejection_unit::checked(
                &text,
                "for-conditional-alias.ko",
                rooted,
                standard_environments(),
            );
            let diagnostics = owned.diagnostics();
            if !reject {
                if !diagnostics.is_empty() {
                    failures.push(format!("{label}/{rooted}: {diagnostics:?}"));
                } else {
                    assert!(owned.validate().is_ok(), "{label}/{rooted}");
                }
                continue;
            }
            let [escape] = diagnostics else {
                panic!("{label}/{rooted}: {diagnostics:?}");
            };
            assert_eq!(escape.code().to_string(), "L0137", "{label}/{rooted}");
            assert_eq!(sources.slice(escape.primary_span()), Ok("optional!!"));
            let labels = escape.details().iter().filter_map(|detail| match detail {
                DiagnosticDetail::Label(label) => sources.slice(label.span()).ok(),
                _ => None,
            });
            assert!(labels.eq(["{ read(xs) }"]));
            assert!(owned.loans().is_empty() && owned.drops().is_empty());
            assert!(owned.captures().is_empty() && owned.value_deliveries().is_empty());
            assert!(owned.validate().is_err());
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
