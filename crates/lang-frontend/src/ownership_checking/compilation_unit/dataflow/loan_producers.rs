//! Actual append provenance, not a new loan or a callable lifecycle certificate.
use super::{Checker, UnitLoanFact};
impl Checker<'_> {
    pub(super) fn push_loan(&mut self, loan: UnitLoanFact) {
        self.observe_callback_operand_loan(&loan);
        self.observe_alias_view_fact(&loan);
        self.loans.push(loan);
    }
}
