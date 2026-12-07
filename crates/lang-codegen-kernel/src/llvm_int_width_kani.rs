use super::llvm_int_width::{LlvmIntWidth, classify_llvm_int_width, llvm_int_width_bits};

#[kani::proof]
fn verify_codegen_llvm_int_width_roundtrip_full_u16() {
    let bits: u16 = kani::any();
    if let Some(w) = classify_llvm_int_width(bits) {
        assert_eq!(llvm_int_width_bits(w), bits);
    }
}

#[kani::proof]
fn verify_codegen_llvm_int_width_enum_bijection_exhaustive() {
    let idx: u8 = kani::any();
    kani::assume(idx < 4);
    let w = match idx {
        0 => LlvmIntWidth::I8,
        1 => LlvmIntWidth::I16,
        2 => LlvmIntWidth::I32,
        _ => LlvmIntWidth::I64,
    };
    let bits = llvm_int_width_bits(w);
    assert_eq!(classify_llvm_int_width(bits), Some(w));
    assert_eq!(bits % 8, 0);
}

#[kani::proof]
fn verify_codegen_llvm_int_width_nonstandard_none_full_u16() {
    let bits: u16 = kani::any();
    kani::assume(bits != 8 && bits != 16 && bits != 32 && bits != 64);
    assert!(classify_llvm_int_width(bits).is_none());
}
