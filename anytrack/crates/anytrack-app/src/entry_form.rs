//! Form that turns UI state into a new `Entry` and hands it to the store.
//!
//! Only the "Count" kind is wired up end-to-end here to keep the sketch short;
//! Time and Money follow the same pattern and are flagged with TODOs.

use nsh_base::prelude::*;
use nsh_core::prelude::*;

use anytrack_core::{Category, Entry, EntryKind, InMemoryStore, Store};

pub fn view(store: State<InMemoryStore>) -> impl IntoElement {
    let categories = store.categories().unwrap_or_default();
    let selected = use_state::<Option<Category>>(|| categories.first().cloned());
    let count = use_state(|| 1u64);
    let note = use_state(String::new);

    let on_save = {
        let store = store.clone();
        let selected = selected.clone();
        let count = count.clone();
        let note = note.clone();
        move || {
            if let Some(cat) = selected.get().as_ref() {
                let entry = Entry::new(
                    cat.id,
                    EntryKind::Count { value: count.get(), unit: None },
                    note.get().clone(),
                );
                let _ = store.add_entry(entry);
                navigate_back();
            }
        }
    };

    view()
        .flex_col()
        .p_4()
        .gap_3()
        .child(text("Category"))
        .child(picker(categories, selected.clone()))
        .child(text("Count"))
        .child(number_input().value(count.clone()))
        .child(text("Note"))
        .child(text_input().value(note.clone()))
        .child(button("Save").on_press(on_save))
}

fn picker(categories: Vec<Category>, selected: State<Option<Category>>) -> impl IntoElement {
    view().flex_row().gap_2().children(each(categories, move |c| {
        let selected = selected.clone();
        let is_on = selected.get().as_ref().map(|s| s.id) == Some(c.id);
        chip(&c.name, is_on).on_press(move || selected.set(Some(c.clone())))
    }))
}
