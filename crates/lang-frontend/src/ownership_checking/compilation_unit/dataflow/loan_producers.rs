//! Actual append provenance, not a new loan or a callable lifecycle certificate.
use super::{Checker, OwnershipCheckingError, UnitLoanFact, UnitLoanTarget};

impl Checker<'_> {
    pub(super) fn push_loan(&mut self, loan: UnitLoanFact) -> Result<(), OwnershipCheckingError> {
        // 元素字段借的是整个元素；登记后该成员才离开 `IndexPlace` 暂缓。
        if matches!(loan.target(), UnitLoanTarget::Place(_)) {
            self.prove_element_field(loan.argument().expression())?;
        }
        self.observe_callback_operand_loan(&loan);
        self.observe_alias_view_fact(&loan);
        self.loans.push(loan);
        Ok(())
    }
}
