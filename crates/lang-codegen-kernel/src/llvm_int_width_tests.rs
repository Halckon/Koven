use super::llvm_int_width::{LlvmIntWidth, classify_llvm_int_width, llvm_int_width_bits};

#[test]
fn llvm_int_width_roundtrip_examples() {
    for (bits, w) in [
        (8, LlvmIntWidth::I8),
        (16, LlvmIntWidth::I16),
        (32, LlvmIntWidth::I32),
        (64, LlvmIntWidth::I64),
    ] {
        assert_eq!(classify_llvm_int_width(bits), Some(w));
        assert_eq!(llvm_int_width_bits(w), bits);
    }
    assert_eq!(classify_llvm_int_width(1), None);
    assert_eq!(classify_llvm_int_width(128), None);
}
