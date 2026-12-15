use std::path::PathBuf;

pub const MAX_SHELF_ITEMS: usize = 4;

#[derive(Clone, Debug, Default)]
pub struct FileShelf {
    items: Vec<PathBuf>,
}

impl FileShelf {
    pub fn items(&self) -> &[PathBuf] {
        &self.items
    }

    pub fn add<I>(&mut self, paths: I) -> usize
    where
        I: IntoIterator<Item = PathBuf>,
    {
        let mut added = 0;
        for path in paths {
            if self.items.len() == MAX_SHELF_ITEMS {
                break;
            }
            if !self.items.contains(&path) {
                self.items.push(path);
                added += 1;
            }
        }
        added
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{FileShelf, MAX_SHELF_ITEMS};
    use std::path::PathBuf;

    #[test]
    fn shelf_is_bounded_deduplicated_and_clearable() {
        let mut shelf = FileShelf::default();
        let a = PathBuf::from(r"C:\files\a.txt");
        let b = PathBuf::from(r"C:\files\b.txt");
        let added = shelf.add([
            a.clone(),
            a.clone(),
            b.clone(),
            PathBuf::from(r"C:\files\c.txt"),
            PathBuf::from(r"C:\files\d.txt"),
            PathBuf::from(r"C:\files\e.txt"),
        ]);

        assert_eq!(added, MAX_SHELF_ITEMS);
        assert_eq!(shelf.items().len(), MAX_SHELF_ITEMS);
        assert_eq!(shelf.items()[0], a);
        assert_eq!(shelf.items()[1], b);

        shelf.clear();
        assert!(shelf.items().is_empty());
    }
}
