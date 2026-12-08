//! Pure admission gates for scoped owning callable pack signatures and worker headers.

/// Returns true iff a `PackScopedOwningCallable` operand/result shape is valid.
pub const fn scoped_pack_shape_valid(
    params_empty: bool,
    returns_empty: bool,
    never_returns: bool,
    captures_nonempty: bool,
    captures_allowed: bool,
    result_is_carrier: bool,
) -> bool {
    params_empty
        && returns_empty
        && !never_returns
        && captures_nonempty
        && captures_allowed
        && result_is_carrier
}

/// Returns true iff a direct scoped-owning-callable worker header is valid.
#[allow(clippy::too_many_arguments)]
pub const fn scoped_worker_header_valid(
    owner_count: usize,
    owners_distinct_if_two: bool,
    all_value_carriers: bool,
    has_receiver: bool,
    has_returns: bool,
    has_borrow_return: bool,
    has_carrier_return: bool,
    never_returns: bool,
) -> bool {
    all_value_carriers
        && (owner_count != 2 || owners_distinct_if_two)
        && !has_receiver
        && !has_returns
        && !has_borrow_return
        && !has_carrier_return
        && !never_returns
}
