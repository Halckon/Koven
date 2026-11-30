use super::body;

type OwnerCallWitness = (
    lang_frontend::type_checking::UnitExpressionId,
    crate::ssa::model::FunctionId,
    Vec<usize>,
    Option<usize>,
);
thread_local! {
    static OWNER_CALLS: std::cell::RefCell<Option<Vec<OwnerCallWitness>>> = const { std::cell::RefCell::new(None) };
}
pub(crate) fn observe_owner_calls<T>(lower: impl FnOnce() -> T) -> (T, Vec<OwnerCallWitness>) {
    OWNER_CALLS.with(|events| *events.borrow_mut() = Some(Vec::new()));
    let result = lower();
    let events = OWNER_CALLS.with(|events| events.borrow_mut().take().unwrap_or_default());
    (result, events)
}
pub(super) fn record_owner_call(
    call: lang_frontend::type_checking::UnitExpressionId,
    callee: crate::ssa::model::FunctionId,
    arguments: &[body::Slot],
    receipt: Option<usize>,
) {
    OWNER_CALLS.with(|events| {
        if let Some(events) = events.borrow_mut().as_mut() {
            events.push((
                call,
                callee,
                arguments.iter().map(|s| s.0).collect(),
                receipt,
            ));
        }
    });
}

type OwnerReturnWitness = (
    lang_frontend::type_checking::UnitExpressionId,
    Option<usize>,
    Option<usize>,
);
thread_local! {
    static OWNER_RETURNS: std::cell::RefCell<Option<Vec<OwnerReturnWitness>>> = const { std::cell::RefCell::new(None) };
}
pub(crate) fn observe_owner_returns<T>(lower: impl FnOnce() -> T) -> (T, Vec<OwnerReturnWitness>) {
    OWNER_RETURNS.with(|events| *events.borrow_mut() = Some(Vec::new()));
    let result = lower();
    let events = OWNER_RETURNS.with(|events| events.borrow_mut().take().unwrap_or_default());
    (result, events)
}
pub(super) fn record_owner_return(
    expression: lang_frontend::type_checking::UnitExpressionId,
    payload: Option<usize>,
    receipt: Option<usize>,
) {
    OWNER_RETURNS.with(|events| {
        if let Some(events) = events.borrow_mut().as_mut() {
            events.push((expression, payload, receipt));
        }
    });
}
