//! C ABI v0.1 public symbol validation and header-guard sanitization helpers.

use super::CAbiError;

/// Validates a public C export symbol name against identifier, entry, runtime, and libc rules.
pub fn validate_c_export_symbol_name(name: &str) -> Result<(), CAbiError> {
    if !is_valid_c_identifier(name) {
        return Err(CAbiError::InvalidCIdentifier(name.to_owned()));
    }
    if name == "main" {
        return Err(CAbiError::ReservedEntrySymbol(name.to_owned()));
    }
    if is_reserved_runtime_or_libc_symbol(name) {
        return Err(CAbiError::RuntimeOrExternalSymbolConflict(name.to_owned()));
    }
    Ok(())
}

fn is_valid_c_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    if !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
        return false;
    }
    !matches!(
        name,
        "auto"
            | "break"
            | "case"
            | "char"
            | "const"
            | "continue"
            | "default"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "extern"
            | "float"
            | "for"
            | "goto"
            | "if"
            | "inline"
            | "int"
            | "long"
            | "register"
            | "restrict"
            | "return"
            | "short"
            | "signed"
            | "sizeof"
            | "static"
            | "struct"
            | "switch"
            | "typedef"
            | "union"
            | "unsigned"
            | "void"
            | "volatile"
            | "while"
            | "_Alignas"
            | "_Alignof"
            | "_Atomic"
            | "_Bool"
            | "_Complex"
            | "_Generic"
            | "_Imaginary"
            | "_Noreturn"
            | "_Static_assert"
            | "_Thread_local"
    )
}

fn is_reserved_runtime_or_libc_symbol(name: &str) -> bool {
    name.starts_with("koven_")
        || name.starts_with("__koven_")
        || matches!(
            name,
            "abort"
                | "atexit"
                | "calloc"
                | "close"
                | "exit"
                | "_exit"
                | "fflush"
                | "fprintf"
                | "free"
                | "fwrite"
                | "malloc"
                | "memcmp"
                | "memcpy"
                | "memmove"
                | "memset"
                | "open"
                | "printf"
                | "pthread_create"
                | "pthread_join"
                | "puts"
                | "read"
                | "realloc"
                | "snprintf"
                | "strcmp"
                | "strlen"
                | "write"
        )
}

pub(super) fn sanitize_header_guard(raw: &str) -> String {
    let mut guard: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    if guard.is_empty() || guard.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        guard.insert_str(0, "KOVEN_");
    }
    guard
}

#[cfg(test)]
mod tests {
    use super::{sanitize_header_guard, validate_c_export_symbol_name};
    use crate::c_abi::CAbiError;

    #[test]
    fn sanitize_header_guard_handles_digits_empty_and_punctuation() {
        assert_eq!(sanitize_header_guard("2d-math.h"), "KOVEN_2D_MATH_H");
        assert_eq!(sanitize_header_guard(""), "KOVEN_");
        assert_eq!(sanitize_header_guard("my-lib/v1"), "MY_LIB_V1");
        assert_eq!(sanitize_header_guard("KOVEN_DEMO_H"), "KOVEN_DEMO_H");
    }

    #[test]
    fn validate_symbol_covers_c11_underscore_keywords_and_runtime_prefixes() {
        assert_eq!(
            validate_c_export_symbol_name("_Static_assert"),
            Err(CAbiError::InvalidCIdentifier("_Static_assert".to_owned()))
        );
        assert_eq!(
            validate_c_export_symbol_name("__koven_internal"),
            Err(CAbiError::RuntimeOrExternalSymbolConflict(
                "__koven_internal".to_owned()
            ))
        );
        assert!(validate_c_export_symbol_name("_valid_leading_underscore").is_ok());
    }
}
