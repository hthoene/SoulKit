//! What the first changes of a request would make, for those behind them.

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Of a table each object that is another one, by its name; of settings all of them.
pub(super) type Planned = Arc<dyn Any + Send + Sync>;

/// What pages would hold after the changes that were looked at so far.
#[derive(Clone, Debug, Default)]
pub(super) struct Earlier(BTreeMap<String, Planned>);

impl Earlier {
    pub(super) fn put(&mut self, page: &str, planned: Planned) {
        self.0.insert(page.to_owned(), planned);
    }

    /// `None`: nothing has changed there.
    pub(super) fn get<T: Any + Send + Sync>(&self, page: &str) -> Option<Arc<T>> {
        let planned = Arc::clone(self.0.get(page)?);
        let planned = planned.downcast();
        if planned.is_err() {
            soulshale_plugin::error!("the page {page} holds something else than it was asked for");
        }
        planned.ok()
    }
}
