//! Which chances of an entry in the odds can be chosen now.

use crate::contract::{Chance, Entry};

/// Returns the chances without the step above the stock. Whatever picks a best chance or a highest
/// spend goes through here: that step only shows what more of the resource would bring.
pub(crate) fn payable(entry: &Entry) -> impl DoubleEndedIterator<Item = &Chance> + Clone {
    entry.chances.iter().filter(|c| c.above_stock != Some(true))
}

/// Returns the step above the stock, if the mod could work it out.
pub(crate) fn above_stock(entry: &Entry) -> Option<&Chance> {
    entry.chances.iter().find(|c| c.above_stock == Some(true))
}
