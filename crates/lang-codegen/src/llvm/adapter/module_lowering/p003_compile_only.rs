//! Nondefault compile verification: no entry wrapper, debug or object emission.
use super::*;

pub(crate) fn verify_without_native_entry(program: &Program) -> Result<(), LlvmAdapterError> {
    let (triple, target_machine) = native_target_machine()?;
    let context = Context::create();
    // The same adapter verifies SSA, lowers and verifies LLVM, and checks entry slots.
    lower_verified_module(
        &context,
        program,
        None,
        None,
        None,
        &triple,
        &target_machine,
    )?;
    Ok(())
}
