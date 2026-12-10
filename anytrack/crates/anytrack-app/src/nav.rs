//! Navigation: three top-level pages (list, add, summary). Each page is
//! a `NavPage` with a title and a body built by the sibling module.

use nsh_base::prelude::*;
use nsh_core::prelude::*;

use anytrack_core::InMemoryStore;

use crate::{entry_form, entry_list, summary};

pub fn entries_page(store: State<InMemoryStore>) -> impl IntoElement {
    nav_page()
        .title("Entries")
        .trailing(nav_link("Add", "/new"))
        .body(entry_list::view(store))
}

pub fn routes(router: &mut Router, store: State<InMemoryStore>) {
    let for_new = store.clone();
    router.route("/new", move || {
        nav_page()
            .title("New entry")
            .body(entry_form::view(for_new.clone()))
    });

    let for_summary = store.clone();
    router.route("/summary", move || {
        nav_page()
            .title("Summary")
            .body(summary::view(for_summary.clone()))
    });
}
