//! Callable provenance from ordinary Unit analysis and phase admission.
use super::*;
use lang_frontend::{
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{OwnershipCheckingError, check_compilation_unit_ownership},
    type_checking::{
        FinalTypeAdmissionError, FinalTypeAdmissionInternalError, UnitTypeKind,
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

#[path = "callable_contract.rs"]
mod contract;

// Only the original clean-analysis preflight; this does not assert CFG origins.
fn unit_preflight(text: &str) {
    for rooted in [false, true] {
        let (_, owned) =
            borrow_rejection_unit::checked(text, "closures.ko", rooted, standard_environments());
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    }
}

// These single-function fixtures prove only their selected empty fact tables.
fn failed_unit(text: &str) -> [lang_frontend::ownership_checking::CompilationUnitOwnership; 2] {
    [false, true].map(|rooted| {
        let (_, owned) =
            borrow_rejection_unit::checked(text, "closures.ko", rooted, standard_environments());
        assert_eq!(unit_codes(&owned), ["L0138"]);
        owned
    })
}

const FUNCTIONS: &str = "fun identity(index: Int): Int = index\n\
                        fun other(index: Int): Int = index + 1\n\
                        fun take(callback: (Int) -> Int): Unit {}\n";

#[test]
fn callable_provenance_preflight_bare_function_alias_group_and_parameter() {
    let text = format!(
        "{FUNCTIONS}\
        fun relay(forwarded: (Int) -> Int): Unit {{ take((forwarded)) }}\n\
        fun use(): Unit {{\n\
            take(identity)\n\
            val named = identity\nval alias = (named)\ntake(alias)\n\
            val lambda: (Int) -> Int = {{ index -> index }}\n\
            val lambdaAlias = (lambda)\ntake(lambdaAlias)\n\
        }}"
    );
    for analysis in contract::unit_cfg_origin::preflight(&text) {
        analysis.assert_borrowed_parameter("relay", "forwarded");
        for name in ["lambda", "lambdaAlias"] {
            assert!(
                matches!(
                    analysis.local_type(name),
                    Some(UnitTypeKind::Function {
                        move_only: false,
                        ..
                    })
                ),
                "{name}: {:?}",
                analysis.local_type(name)
            );
        }
        // SPEC-0389: a uniquely selected ordinary function retains its declaration identity.
        let selected = contract::unit_cfg_origin::known_function_origin(&analysis, "identity");
        for name in ["named", "alias"] {
            assert!(matches!(
                analysis.local_type(name),
                Some(UnitTypeKind::Function { .. })
            ));
            assert_eq!(
                contract::unit_cfg_origin::expression_origin(&analysis, name),
                Some(selected)
            );
        }
        assert_eq!(analysis.lambda_count(), 1);
        assert!(
            analysis
                .owned
                .loans()
                .iter()
                .any(|loan| loan.kind() == LoanKind::Shared)
        );
    }
}

#[test]
fn callable_provenance_preflight_caller_first_pointer_factories() {
    let text = format!(
        "{FUNCTIONS}\
        fun caller(): Unit {{\n\
            val result = factory()\nval alias = (result)\ntake(alias)\n\
            take(namedFactory())\n\
        }}\n\
        fun factory(): (Int) -> Int {{ println(\"factory\")\nreturn ({{ index -> index }}) }}\n\
        fun namedFactory(): (Int) -> Int = (identity)"
    );
    // Preserve successful-analysis observations, not pointer return summaries.
    contract::factory_preflight_unit(&text);
}

#[test]
fn callable_provenance_preflight_legal_returns_outside_pointer_summary() {
    let text = format!(
        "{FUNCTIONS}\
        fun multiple(flag: Boolean): (Int) -> Int {{\n\
            if (flag) {{ return identity }}\nreturn other\n\
        }}\n\
        fun captured(own label: String): (Int) -> Boolean =\n\
            move {{ index -> label == \"captured\" && index == 0 }}"
    );
    // Preserve successful-analysis observations, not pointer return summaries.
    contract::owned_return_capture_preflight_unit(&text);
}

#[test]
fn callable_provenance_preflight_same_and_different_origin_cfg() {
    let text = format!(
        "{FUNCTIONS}\
        fun use(flag: Boolean): Unit {{\n\
            val same: (Int) -> Int = if(flag) {{ identity }} else {{ identity }}\n\
            take(same)\n\
            val different: (Int) -> Int = if(flag) {{ identity }} else {{ other }}\n\
            take(different)\n\
        }}"
    );
    unit_preflight(&text);
    // This preflight checks acceptance, not same/different CFG origin facts.
}

#[test]
fn callable_provenance_preflight_loop_alias_stable_overwrite_and_conflict() {
    for (prefix, replacement) in [
        ("", "identity"),
        ("callback = identity\n", "other"),
        ("", "other"),
    ] {
        let text = format!(
            "{FUNCTIONS}\
            fun use(flag: Boolean): Unit {{\n\
                var callback: (Int) -> Int = identity\n\
                while(flag) {{\n\
                    {prefix}\
                    val alias = (callback)\ntake((alias))\n\
                    callback = {replacement}\n\
                }}\n\
            }}"
        );
        unit_preflight(&text);
        // This preflight checks acceptance, not repeated-use origin facts.
    }
}

#[test]
fn callable_provenance_preflight_ownership_error_suppresses_executable_facts() {
    let text = "fun invalid(label: String): (Int) -> Boolean = move { index -> label == \"borrowed\" && index == 0 }";
    for unit in failed_unit(text) {
        assert!(unit.captures().is_empty());
        assert!(unit.loans().is_empty());
        assert!(unit.drops().is_empty());
    }
}

#[test]
fn callable_provenance_preflight_type_error_and_analysis_witness() {
    for rooted in [false, true] {
        assert_return_type_admission(rooted, "fun invalid(): (Int) -> Int = 1", false);
        assert_return_type_admission(
            rooted,
            "fun valid(): (Int) -> Int = { index -> index }",
            true,
        );
    }
}

fn assert_return_type_admission(rooted: bool, text: &str, valid: bool) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("returns.ko", text).expect("source");
    let parsed = parse_file_twice(&sources, source, "return type fixture");
    assert!(parsed.diagnostics().is_empty());
    let inputs = [if rooted {
        SourceUnitInput::new("root", "returns.ko", source, &parsed)
    } else {
        SourceUnitInput::memory_document(source, &parsed)
    }];
    let (environment, types) = standard_environments();
    let index = index_compilation_unit(&sources, &inputs).expect("index");
    let resolve = || {
        resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
            .expect("names")
            .validate()
            .expect("valid names")
    };
    let names = resolve();
    let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).expect("types");
    let fresh_names = resolve();
    assert!(matches!(
        complete_compilation_unit_types(&sources, &inputs, &fresh_names, &types, &raw),
        Err(FinalTypeAdmissionError::Internal(
            FinalTypeAdmissionInternalError::MismatchedAnalysisIdentity
        ))
    ));
    let complete = complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw);
    if !valid {
        let Err(FinalTypeAdmissionError::Diagnostics(items)) = complete else {
            panic!("invalid return must be rejected by its own final type gate")
        };
        assert_eq!(
            items
                .iter()
                .map(|item| item.code().to_string())
                .collect::<Vec<_>>(),
            ["L0084"]
        );
        assert_eq!(sources.slice(items[0].primary_span()), Ok("1"));
        assert!(
            raw.validate().is_err(),
            "invalid types cannot feed Unit ownership"
        );
        return;
    }
    assert!(complete.expect("final admission").is_same_analysis(&raw));
    let typed = raw.validate().expect("valid original product");
    let owned = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
        .expect("ownership for original types");
    assert!(owned.is_compatible_with(&typed));
    assert!(matches!(
        check_compilation_unit_ownership(&sources, &inputs, &fresh_names, &types, &typed),
        Err(OwnershipCheckingError::MismatchedCompilationUnitTypes)
    ));
}
