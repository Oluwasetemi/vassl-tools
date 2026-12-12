use std::collections::HashMap;

use anyhow::Result;
use vassl_tools_core::{
    AuditEntry, AuthUser, PriceEntry, Product, Project, Quotation, QuotationItem, StockEntry,
    Supplier,
};

/// A record with a database id.
pub(crate) trait Keyed {
    fn key(&self) -> i64;
}

macro_rules! keyed_by_id {
    ($($ty:ty),* $(,)?) => {
        $(impl Keyed for $ty {
            fn key(&self) -> i64 {
                self.id
            }
        })*
    };
}

keyed_by_id!(
    AuditEntry,
    AuthUser,
    PriceEntry,
    Product,
    Project,
    Quotation,
    QuotationItem,
    StockEntry,
    Supplier,
);

/// A list loaded from the database, with its own loading and error state so a failure in one
/// module is shown in that module.
///
/// Rows are looked up by id through an index rebuilt whenever the rows change, because views
/// resolve ids (a price's product, a quotation's project) for every row on every frame.
#[derive(Debug)]
pub(crate) struct Collection<T> {
    pub items: Vec<T>,
    pub loading: bool,
    pub error: Option<String>,
    index: HashMap<i64, usize>,
    /// Bumped whenever `items` is replaced, so caches built from it know to rebuild.
    generation: u64,
}

impl<T> Default for Collection<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            loading: false,
            error: None,
            index: HashMap::new(),
            generation: 0,
        }
    }
}

impl<T: Keyed> Collection<T> {
    /// The row with database id `id`.
    pub fn get(&self, id: i64) -> Option<&T> {
        self.index.get(&id).and_then(|&at| self.items.get(at))
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn start_loading(&mut self) {
        self.loading = true;
        self.error = None;
    }

    pub fn replace(&mut self, items: Vec<T>) {
        self.index = items
            .iter()
            .enumerate()
            .map(|(at, item)| (item.key(), at))
            .collect();
        self.items = items;
        self.generation += 1;
        self.loading = false;
        self.error = None;
    }

    /// Applies a load result. Keeps the previous items when the load failed.
    pub fn finish(&mut self, result: Result<Vec<T>>) {
        match result {
            Ok(items) => self.replace(items),
            Err(err) => {
                self.loading = false;
                self.error = Some(format!("{err:#}"));
            }
        }
    }

    pub fn find(&self, mut matches: impl FnMut(&T) -> bool) -> Option<&T> {
        self.items.iter().find(|item| matches(item))
    }
}

/// Keeps `selected` pointing at a row that still exists, falling back to the first row.
pub(crate) fn keep_selection<T>(selected: &mut Option<i64>, items: &[T], id: impl Fn(&T) -> i64) {
    let still_there = selected.is_some_and(|current| items.iter().any(|item| id(item) == current));
    if !still_there {
        *selected = items.first().map(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Keyed for i64 {
        fn key(&self) -> i64 {
            *self
        }
    }

    #[test]
    fn rows_are_found_by_id_and_replacing_bumps_the_generation() {
        let mut list = Collection::default();
        assert_eq!(list.generation(), 0);
        list.replace(vec![30_i64, 10, 20]);
        assert_eq!(list.get(10), Some(&10));
        assert_eq!(list.get(99), None);
        assert_eq!(list.generation(), 1);
        list.replace(vec![40]);
        assert_eq!(list.get(10), None, "the index follows the new rows");
        assert_eq!(list.get(40), Some(&40));
        assert_eq!(list.generation(), 2);
    }

    #[test]
    fn failed_load_keeps_items_and_records_error() {
        let mut list = Collection::default();
        list.replace(vec![1, 2]);
        list.start_loading();
        list.finish(Err(anyhow::anyhow!("disk full")));
        assert_eq!(list.items, vec![1, 2]);
        assert!(!list.loading);
        assert_eq!(list.error.as_deref(), Some("disk full"));
    }

    #[test]
    fn selection_survives_reload_or_falls_back() {
        let rows = [10_i64, 20, 30];
        let mut selected = Some(20);
        keep_selection(&mut selected, &rows, |row| *row);
        assert_eq!(selected, Some(20));

        let mut gone = Some(99);
        keep_selection(&mut gone, &rows, |row| *row);
        assert_eq!(gone, Some(10));

        let mut none = Some(1);
        keep_selection(&mut none, &[] as &[i64], |row| *row);
        assert_eq!(none, None);
    }
}
