//! App chrome: sidebar + content area wrapped in a `NavStack`.

use nsh_base::prelude::*;
use nsh_core::prelude::*;

use anytrack_core::InMemoryStore;

use crate::nav;

pub fn shell(store: State<InMemoryStore>) -> impl IntoElement {
    nav_stack()
        .id("root")
        .root(nav::entries_page(store.clone()))
        .with_router(move |router| nav::routes(router, store.clone()))
}
