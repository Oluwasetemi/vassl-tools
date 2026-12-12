use anyhow::Result;

/// A list loaded from the database, with its own loading and error state so a failure in one
/// module is shown in that module.
#[derive(Debug)]
pub(crate) struct Collection<T> {
    pub items: Vec<T>,
    pub loading: bool,
    pub error: Option<String>,
}

impl<T> Default for Collection<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            loading: false,
            error: None,
        }
    }
}

impl<T> Collection<T> {
    pub fn start_loading(&mut self) {
        self.loading = true;
        self.error = None;
    }

    pub fn replace(&mut self, items: Vec<T>) {
        self.items = items;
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
