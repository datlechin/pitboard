//! The order accounts are listed in, and tried in by an order that keeps it.

use super::{Result, Settled};
use crate::state::{self, Account, Key};

/// Puts the accounts `first` names before the others; every account, in its new order.
pub(crate) fn put_first(settled: Settled, first: &[Key]) -> Result<Vec<Key>> {
    let Settled {
        _exclusive,
        mut state,
        ctx,
        permit,
    } = settled;
    state.put_first(first)?;
    state::save(&ctx, permit, &state)?;
    Ok(state.accounts.iter().map(Account::key).collect())
}
