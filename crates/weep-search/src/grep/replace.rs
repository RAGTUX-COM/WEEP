use super::{binary, FileMatches, GrepQuery, BIG_FILE_BYTES};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::ops::Range;

fn overwrite(file: &mut File, text: &str) -> io::Result<()> {
    file.rewind()?;
    file.write_all(text.as_bytes())?;
    file.set_len(text.len() as u64)
}

impl GrepQuery {
    /// Verify and change a closed file on the same handle. Opening by name
    /// a second time could truncate a different file or recreate a deleted one.
    pub fn replace_on_disk(&self, listed: &FileMatches, replacement: &str) -> io::Result<usize> {
        let path = &listed.path;
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() || meta.permissions().readonly() {
            return Err(io::Error::other("Not a writable file"));
        }
        let mut options = OpenOptions::new();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            };
            options
                .share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let mut file = options.read(true).write(true).open(path)?;
        file.try_lock()?;
        let meta = file.metadata()?;
        if !meta.is_file() || (!self.options.search_big_files && meta.len() > BIG_FILE_BYTES) {
            return Err(io::Error::other("File changed on disk"));
        }
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        let edits = self
            .checked_edits(listed, &text, replacement)
            .ok_or_else(|| io::Error::other("Search results have changed"))?;
        let count = edits.count();
        if count == 0 {
            return Ok(0);
        }
        if let Err(error) = overwrite(&mut file, &edits.into_text()) {
            if let Err(restore) = overwrite(&mut file, &text) {
                return Err(io::Error::other(format!(
                    "{error}. Could not restore the original: {restore}"
                )));
            }
            return Err(error);
        }
        Ok(count)
    }

    /// Recheck the listed matches in the current text. An unrelated edit
    /// between matching rows is fine, an extra or missing match is not.
    pub fn checked_edits<'a>(
        &self,
        file: &FileMatches,
        text: &'a str,
        replacement: &str,
    ) -> Option<FileEdits<'a>> {
        if binary(text.as_bytes()) {
            return None;
        }
        // The editor normalizes CRLF on load. A closed file is edited as is.
        let windows;
        let replacement = if replacement.contains('\n') && text.contains("\r\n") {
            windows = replacement.replace("\r\n", "\n").replace('\n', "\r\n");
            &windows
        } else {
            replacement
        };
        let mut listed = file
            .lines
            .iter()
            .filter(|l| !l.ranges.is_empty())
            .peekable();
        let mut changes = Vec::new();
        let mut start = 0;
        for (row, raw) in text.split('\n').enumerate() {
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            if let Some(hit) = listed.next_if(|l| l.row == row) {
                if line != hit.text || self.find_up_to(line, hit.ranges.len() + 1) != hit.ranges {
                    return None;
                }
                for range in &hit.ranges {
                    let with = self.replacement_for(line, range.clone(), replacement);
                    if line[range.clone()] != with {
                        changes.push((start + range.start..start + range.end, with));
                    }
                }
            } else if !self.find_up_to(line, 1).is_empty() {
                return None;
            }
            start += raw.len() + 1;
        }
        listed
            .next()
            .is_none()
            .then_some(FileEdits { text, changes })
    }
}

/// Byte ranges in one verified copy of the text.
pub struct FileEdits<'a> {
    text: &'a str,
    changes: Vec<(Range<usize>, String)>,
}

impl FileEdits<'_> {
    pub fn count(&self) -> usize {
        self.changes.len()
    }

    pub fn into_text(self) -> String {
        let mut out = String::with_capacity(self.text.len());
        let mut last = 0;
        for (range, with) in self.changes {
            out.push_str(&self.text[last..range.start]);
            out.push_str(&with);
            last = range.end;
        }
        out.push_str(&self.text[last..]);
        out
    }

    /// The editor takes character offsets, in the same order, for one undo.
    pub fn into_char_ranges(mut self) -> Vec<(Range<usize>, String)> {
        let mut byte = 0;
        let mut chars = 0;
        for (range, _) in &mut self.changes {
            let start = chars + self.text[byte..range.start].chars().count();
            chars = start + self.text[range.clone()].chars().count();
            byte = range.end;
            *range = start..chars;
        }
        self.changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GrepOptions, Results};

    #[test]
    fn only_listed_matches_change_and_the_file_keeps_its_identity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prices.txt");
        fs::write(&path, "price price\r\nfirst\r\n").unwrap();
        let q = GrepQuery::new("price", GrepOptions::default()).unwrap();
        let hits = Results::search(q.clone(), dir.path(), &[]);
        let listed = &hits.files()[0];
        let link = dir.path().join("alias");
        fs::hard_link(&path, &link).unwrap();
        for with in ["цена в рублях\nна складе", "", "fee", "price"] {
            fs::write(&path, "price price\r\n🍒\r\n").unwrap();
            let expected = if with == "price" { 0 } else { 2 };
            assert_eq!(q.replace_on_disk(listed, with).unwrap(), expected);
            let with = with.replace('\n', "\r\n");
            assert_eq!(
                fs::read_to_string(&link).unwrap(),
                format!("{with} {with}\r\n🍒\r\n")
            );
        }
    }

    #[test]
    fn a_closed_file_can_change_type_or_disappear_after_search() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prices.txt");
        let text = "price\nfirst";
        fs::write(&path, text).unwrap();
        let q = GrepQuery::new("price", GrepOptions::default()).unwrap();
        let hits = Results::search(q.clone(), dir.path(), &[]);
        let replace = || q.replace_on_disk(&hits.files()[0], "fee");
        let one = hits.to_replace_one(0, "fee").unwrap();
        assert!(one.range_in("price\nabc\0def").is_none());
        let busy = File::options().read(true).write(true).open(&path).unwrap();
        busy.try_lock().unwrap();
        assert!(replace().is_err());
        drop(busy);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        let binary = format!("price\n{}\0", "a".repeat(9000));
        for changed in ["price\nabc\0def", "price\nprice", "price dropped", &binary] {
            fs::write(&path, changed).unwrap();
            assert!(replace().is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), changed);
        }
        assert!(one.range_in(&binary).is_none());
        assert!(Results::search(q.clone(), dir.path(), &[]).is_empty());
        fs::remove_file(&path).unwrap();
        assert!(replace().is_err());
        assert!(!path.exists());
    }
}
