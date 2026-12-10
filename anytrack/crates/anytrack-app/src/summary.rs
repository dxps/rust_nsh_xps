//! Totals per category, rolled up through `anytrack_core::store::summarize`.

use nsh_base::prelude::*;
use nsh_core::prelude::*;

use anytrack_core::store::summarize;
use anytrack_core::{CategoryId, InMemoryStore, Store};

pub fn view(store: State<InMemoryStore>) -> impl IntoElement {
    let categories: std::collections::HashMap<CategoryId, _> = store
        .categories()
        .unwrap_or_default()
        .into_iter()
        .map(|c| (c.id, c))
        .collect();
    let totals = summarize(store.entries().unwrap_or_default());

    let mut rows: Vec<_> = totals.into_iter().collect();
    rows.sort_by(|a, b| {
        categories
            .get(&a.0)
            .map(|c| c.name.as_str())
            .unwrap_or("")
            .cmp(
                categories
                    .get(&b.0)
                    .map(|c| c.name.as_str())
                    .unwrap_or(""),
            )
    });

    list_view().children(each(rows, move |(cat_id, t)| {
        let name = categories
            .get(&cat_id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "(unknown)".into());
        let hours = t.time.seconds / 3600;
        let minutes = (t.time.seconds % 3600) / 60;
        let money_line = t
            .money
            .iter()
            .map(|(cur, amt)| format!("{amt} {cur}"))
            .collect::<Vec<_>>()
            .join(" · ");

        view()
            .px_4()
            .py_2()
            .flex_col()
            .child(text(name))
            .child(text(format!(
                "{hours}h {minutes:02}m   {money_line}   count: {}",
                t.count
            )))
    }))
}
