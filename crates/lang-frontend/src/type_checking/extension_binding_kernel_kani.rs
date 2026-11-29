//! Kani 有界模型检验 harness：验证 `extension_binding_kernel` 的短路授权门与文本扩展签名矩阵。

use super::{
    extension_binding_kernel::{
        can_bind_range_extension_by, can_bind_text_extension_by, text_extension_signature_matches,
    },
    text_extension::{TextExtensionKind, TextSignatureType},
};

fn any_text_kind() -> TextExtensionKind {
    match kani::any::<u8>() & 3 {
        0 => TextExtensionKind::ByteLength,
        1 => TextExtensionKind::ToBytes,
        2 => TextExtensionKind::SliceBytes,
        _ => TextExtensionKind::CheckedPlus,
    }
}

fn any_sig_type() -> TextSignatureType {
    match kani::any::<u8>() % 6 {
        0 => TextSignatureType::Int,
        1 => TextSignatureType::String,
        2 => TextSignatureType::Bytes,
        3 => TextSignatureType::NullableString,
        4 => TextSignatureType::TextResult,
        _ => TextSignatureType::Other,
    }
}

#[kani::proof]
fn verify_range_extension_bind_gate_and_short_circuit_exhaustive() {
    let authorized: bool = kani::any();
    let is_borrow: bool = kani::any();
    let is_receiver: bool = kani::any();
    let elem_ok: bool = kani::any();
    let spans_ok: bool = kani::any();

    let mut elem_called = false;
    let mut spans_called = false;
    let res = can_bind_range_extension_by(
        authorized,
        is_borrow,
        is_receiver,
        || {
            elem_called = true;
            elem_ok
        },
        || {
            spans_called = true;
            spans_ok
        },
    );

    assert_eq!(
        res,
        authorized && is_borrow && is_receiver && elem_ok && spans_ok
    );
    assert_eq!(elem_called, authorized && is_borrow && is_receiver);
    assert_eq!(
        spans_called,
        authorized && is_borrow && is_receiver && elem_ok
    );
}

#[kani::proof]
fn verify_text_extension_bind_gate_and_short_circuit_exhaustive() {
    let authorized: bool = kani::any();
    let span_ok: bool = kani::any();
    let mut span_called = false;

    let res = can_bind_text_extension_by(authorized, || {
        span_called = true;
        span_ok
    });

    assert_eq!(res, authorized && span_ok);
    assert_eq!(span_called, authorized);
}

#[kani::proof]
fn verify_text_extension_signature_matches_len_3_exhaustive() {
    let kind = any_text_kind();
    let len: usize = kani::any();
    kani::assume(len <= 3);
    let buf = [any_sig_type(), any_sig_type(), any_sig_type()];
    let params = &buf[..len];
    let result = any_sig_type();

    let matched = text_extension_signature_matches(kind, params, result);
    if result == TextSignatureType::Other {
        assert!(!matched);
    }
    if len == 3 {
        assert!(!matched);
    }
    match kind {
        TextExtensionKind::ByteLength => {
            assert_eq!(matched, len == 0 && result == TextSignatureType::Int);
        }
        TextExtensionKind::ToBytes => {
            assert_eq!(matched, len == 0 && result == TextSignatureType::Bytes);
        }
        TextExtensionKind::SliceBytes => {
            assert_eq!(
                matched,
                len == 2
                    && params[0] == TextSignatureType::Int
                    && params[1] == TextSignatureType::Int
                    && result == TextSignatureType::TextResult
            );
        }
        TextExtensionKind::CheckedPlus => {
            assert_eq!(
                matched,
                len == 1
                    && params[0] == TextSignatureType::String
                    && result == TextSignatureType::NullableString
            );
        }
    }
}
