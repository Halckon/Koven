use lang_frontend::ownership_checking::UnitDropTarget;

type OwnerDropWitness = (UnitDropTarget, usize, usize, Option<(usize, usize, usize)>);
thread_local! {
    static OWNER_DROPS: std::cell::RefCell<Option<Vec<OwnerDropWitness>>> = const { std::cell::RefCell::new(None) };
}

/// Observe only Drop operations already emitted by the production emitter.
pub(crate) fn observe_owner_drops<T>(lower: impl FnOnce() -> T) -> (T, Vec<OwnerDropWitness>) {
    OWNER_DROPS.with(|events| *events.borrow_mut() = Some(Vec::new()));
    let result = lower();
    let events = OWNER_DROPS.with(|events| events.borrow_mut().take().unwrap_or_default());
    (result, events)
}

pub(super) fn record_owner_drop(
    target: UnitDropTarget,
    index: usize,
    slot: usize,
    receipt: Option<(usize, usize, usize)>,
) {
    OWNER_DROPS.with(|events| {
        if let Some(events) = events.borrow_mut().as_mut() {
            events.push((target, index, slot, receipt));
        }
    });
}
