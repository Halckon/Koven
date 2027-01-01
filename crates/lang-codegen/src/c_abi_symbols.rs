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

/// Validates a C11/C++17 struct field name (member namespace: rejects keywords and reserved macros).
pub(crate) fn validate_c_field_name(name: &str) -> Result<(), CAbiError> {
    if !is_valid_c_identifier(name) {
        return Err(CAbiError::InvalidCIdentifier(name.to_owned()));
    }
    if is_implementation_reserved_identifier(name)
        || name == "KOVEN_API"
        || is_stdint_or_stddef_reserved(name)
    {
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
        // C11 keywords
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
            // C++17 keywords and alternative operator tokens (public headers support C++17)
            | "alignas"
            | "alignof"
            | "and"
            | "and_eq"
            | "asm"
            | "bitand"
            | "bitor"
            | "bool"
            | "catch"
            | "char16_t"
            | "char32_t"
            | "class"
            | "compl"
            | "constexpr"
            | "const_cast"
            | "decltype"
            | "delete"
            | "dynamic_cast"
            | "explicit"
            | "export"
            | "false"
            | "friend"
            | "mutable"
            | "namespace"
            | "new"
            | "noexcept"
            | "not"
            | "not_eq"
            | "nullptr"
            | "operator"
            | "or"
            | "or_eq"
            | "private"
            | "protected"
            | "public"
            | "reinterpret_cast"
            | "static_assert"
            | "static_cast"
            | "template"
            | "this"
            | "thread_local"
            | "throw"
            | "true"
            | "try"
            | "typeid"
            | "typename"
            | "using"
            | "virtual"
            | "wchar_t"
            | "xor"
            | "xor_eq"
    )
}

fn is_stdint_or_stddef_reserved(name: &str) -> bool {
    // Exact <stdint.h> / <stddef.h> typedefs and non-width macros
    if matches!(
        name,
        "intmax_t"
            | "uintmax_t"
            | "intptr_t"
            | "uintptr_t"
            | "size_t"
            | "ptrdiff_t"
            | "max_align_t"
            | "rsize_t"
            | "NULL"
            | "INTPTR_MIN"
            | "INTPTR_MAX"
            | "INTPTR_WIDTH"
            | "UINTPTR_MAX"
            | "UINTPTR_WIDTH"
            | "INTMAX_MIN"
            | "INTMAX_MAX"
            | "INTMAX_C"
            | "INTMAX_WIDTH"
            | "UINTMAX_MAX"
            | "UINTMAX_C"
            | "UINTMAX_WIDTH"
            | "PTRDIFF_MIN"
            | "PTRDIFF_MAX"
            | "PTRDIFF_WIDTH"
            | "SIG_ATOMIC_MIN"
            | "SIG_ATOMIC_MAX"
            | "SIG_ATOMIC_WIDTH"
            | "SIZE_MAX"
            | "SIZE_WIDTH"
            | "RSIZE_MAX"
            | "WCHAR_MIN"
            | "WCHAR_MAX"
            | "WCHAR_WIDTH"
            | "WINT_MIN"
            | "WINT_MAX"
            | "WINT_WIDTH"
    ) {
        return true;
    }

    // Width-parameterized <stdint.h> typedefs: int{,least,fast}{N}_t and uint{,least,fast}{N}_t
    if let Some(stem) = name.strip_suffix("_t") {
        let width = stem
            .strip_prefix("int_least")
            .or_else(|| stem.strip_prefix("uint_least"))
            .or_else(|| stem.strip_prefix("int_fast"))
            .or_else(|| stem.strip_prefix("uint_fast"))
            .or_else(|| stem.strip_prefix("int"))
            .or_else(|| stem.strip_prefix("uint"));
        if matches!(width, Some("8" | "16" | "32" | "64")) {
            return true;
        }
    }

    // Width-parameterized <stdint.h> limit, constant, and width macros
    for (prefixes, suffixes) in [
        (
            &["INT", "INT_LEAST", "INT_FAST"][..],
            &["_MIN", "_MAX", "_WIDTH"][..],
        ),
        (
            &["UINT", "UINT_LEAST", "UINT_FAST"][..],
            &["_MAX", "_WIDTH"][..],
        ),
        (&["INT", "UINT"][..], &["_C"][..]),
    ] {
        for prefix in prefixes {
            if let Some(rest) = name.strip_prefix(prefix) {
                for suffix in suffixes {
                    if let Some(width) = rest.strip_suffix(suffix)
                        && matches!(width, "8" | "16" | "32" | "64")
                    {
                        return true;
                    }
                }
            }
        }
    }

    false
}

fn is_implementation_reserved_identifier(name: &str) -> bool {
    // C11 §7.1.3 & C++17 §17.6.4.3.2 reserve identifiers beginning with `__` or `_[A-Z]`
    // (which includes predefined compiler macros such as `__GNUC__`, `__clang__`,
    // `__cplusplus`, `__STDC__`, and `_LP64`).
    name.starts_with("__")
        || name
            .strip_prefix('_')
            .and_then(|rest| rest.as_bytes().first())
            .is_some_and(u8::is_ascii_uppercase)
}

fn is_reserved_runtime_or_libc_symbol(name: &str) -> bool {
    name.starts_with("koven_")
        || is_implementation_reserved_identifier(name)
        || name == "KOVEN_API"
        || is_stdint_or_stddef_reserved(name)
        || matches!(
            name,
            // Common libc / POSIX symbols
            "abort"
                | "atexit"
                | "bsearch"
                | "calloc"
                | "close"
                | "exit"
                | "_exit"
                | "fclose"
                | "fflush"
                | "fopen"
                | "fprintf"
                | "fread"
                | "free"
                | "fseek"
                | "ftell"
                | "fwrite"
                | "getenv"
                | "malloc"
                | "memchr"
                | "memcmp"
                | "memcpy"
                | "memmove"
                | "memset"
                | "open"
                | "popen"
                | "printf"
                | "pthread_create"
                | "pthread_join"
                | "puts"
                | "qsort"
                | "raise"
                | "read"
                | "realloc"
                | "remove"
                | "rename"
                | "signal"
                | "snprintf"
                | "strchr"
                | "strcmp"
                | "strdup"
                | "strerror"
                | "strlen"
                | "strncmp"
                | "strncpy"
                | "system"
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

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Converts a library name (e.g., `my-math-2`) into a deterministic, collision-resistant
/// `KOVEN_<NAME>_<FNV1A64_HEX>_H` header guard that distinguishes raw names such as
/// `foo-bar`, `foo_bar`, and `Foo_bar`.
#[must_use]
pub fn sanitize_library_header_guard(lib_name: &str) -> String {
    let sanitized: String = lib_name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    let hash = fnv1a_64(lib_name.as_bytes());
    format!("KOVEN_{sanitized}_{hash:016X}_H")
}

#[cfg(test)]
mod tests {
    use super::{
        sanitize_header_guard, sanitize_library_header_guard, validate_c_export_symbol_name,
    };
    use crate::c_abi::CAbiError;

    #[test]
    fn sanitize_header_guard_handles_digits_empty_and_punctuation() {
        assert_eq!(sanitize_header_guard("2d-math.h"), "KOVEN_2D_MATH_H");
        assert_eq!(sanitize_header_guard(""), "KOVEN_");
        assert_eq!(sanitize_header_guard("my-lib/v1"), "MY_LIB_V1");
        assert_eq!(sanitize_header_guard("KOVEN_DEMO_H"), "KOVEN_DEMO_H");

        let g_math = sanitize_library_header_guard("my-math-2");
        assert!(g_math.starts_with("KOVEN_MY_MATH_2_") && g_math.ends_with("_H"));
        assert_eq!(g_math, sanitize_library_header_guard("my-math-2"));

        let g_num = sanitize_library_header_guard("2d_math");
        assert!(g_num.starts_with("KOVEN_2D_MATH_") && g_num.ends_with("_H"));

        // Distinct raw library names that normalize to the same uppercase prefix must not collide.
        let g_dash = sanitize_library_header_guard("foo-bar");
        let g_under = sanitize_library_header_guard("foo_bar");
        let g_case = sanitize_library_header_guard("Foo_bar");
        assert_ne!(g_dash, g_under);
        assert_ne!(g_under, g_case);
        assert_ne!(g_dash, g_case);
    }

    #[test]
    fn validate_symbol_covers_c11_underscore_keywords_and_runtime_prefixes() {
        assert_eq!(
            validate_c_export_symbol_name("_Static_assert"),
            Err(CAbiError::InvalidCIdentifier("_Static_assert".to_owned()))
        );
        assert_eq!(
            validate_c_export_symbol_name(""),
            Err(CAbiError::InvalidCIdentifier(String::new()))
        );
        assert_eq!(
            validate_c_export_symbol_name("计算"),
            Err(CAbiError::InvalidCIdentifier("计算".to_owned()))
        );
        assert_eq!(
            validate_c_export_symbol_name("__koven_internal"),
            Err(CAbiError::RuntimeOrExternalSymbolConflict(
                "__koven_internal".to_owned()
            ))
        );
        for cpp_kw in ["class", "namespace", "template", "nullptr", "bool", "and"] {
            assert_eq!(
                validate_c_export_symbol_name(cpp_kw),
                Err(CAbiError::InvalidCIdentifier(cpp_kw.to_owned()))
            );
        }
        for header_reserved in [
            "KOVEN_API",
            "__GNUC__",
            "__clang__",
            "__cplusplus",
            "__STDC__",
            "_LP64",
            "_STDINT_H",
            "int32_t",
            "uint64_t",
            "intmax_t",
            "uintmax_t",
            "int_least16_t",
            "uint_fast32_t",
            "size_t",
            "NULL",
            "INT32_MAX",
            "INT8_MIN",
            "UINT64_C",
            "INT_LEAST32_MAX",
            "UINT_FAST64_MAX",
            "INTMAX_C",
            "SIZE_MAX",
            "PTRDIFF_MIN",
        ] {
            assert_eq!(
                validate_c_export_symbol_name(header_reserved),
                Err(CAbiError::RuntimeOrExternalSymbolConflict(
                    header_reserved.to_owned()
                ))
            );
        }
        for libc_sym in [
            "memchr", "popen", "strchr", "strncmp", "strncpy", "strdup", "strerror", "qsort",
            "bsearch", "signal", "raise", "getenv", "system", "fopen", "fclose", "fread", "fseek",
            "ftell", "remove", "rename",
        ] {
            assert_eq!(
                validate_c_export_symbol_name(libc_sym),
                Err(CAbiError::RuntimeOrExternalSymbolConflict(
                    libc_sym.to_owned()
                ))
            );
        }
        assert_eq!(
            validate_c_export_symbol_name("main"),
            Err(CAbiError::ReservedEntrySymbol("main".to_owned()))
        );
        assert_eq!(
            validate_c_export_symbol_name("koven_custom"),
            Err(CAbiError::RuntimeOrExternalSymbolConflict(
                "koven_custom".to_owned()
            ))
        );
        assert!(validate_c_export_symbol_name("_valid_leading_underscore").is_ok());
    }

    #[test]
    fn validate_c_field_name_rejects_keywords_and_reserved_macros_but_allows_libc_names() {
        use super::validate_c_field_name;

        assert_eq!(
            validate_c_field_name("class"),
            Err(CAbiError::InvalidCIdentifier("class".to_owned()))
        );
        assert_eq!(
            validate_c_field_name("KOVEN_API"),
            Err(CAbiError::RuntimeOrExternalSymbolConflict(
                "KOVEN_API".to_owned()
            ))
        );
        assert_eq!(
            validate_c_field_name("size_t"),
            Err(CAbiError::RuntimeOrExternalSymbolConflict(
                "size_t".to_owned()
            ))
        );
        assert!(validate_c_field_name("read").is_ok());
        assert!(validate_c_field_name("write").is_ok());
        assert!(validate_c_field_name("value").is_ok());
    }
}
