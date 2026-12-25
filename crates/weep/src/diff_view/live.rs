//! One background read at a time. A status poll can re-order the list
//! while an expensive file is loading. Keep its place in the queue and
//! publish each result as soon as it arrives.

use super::*;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Reads {
    pending: VecDeque<(usize, String)>,
    running: Option<(String, gpui::Task<()>)>,
    pub error: Option<String>,
}

impl Reads {
    pub fn invalidate(&mut self, key: &str) {
        if self.running.as_ref().is_some_and(|(k, _)| k == key) {
            self.running = None;
        }
    }

    /// Remap existing work by key before adding this poll's files. Repeated
    /// polls must not keep the last card waiting behind the first one.
    fn queue(&mut self, requests: Vec<(usize, String)>, first: Option<usize>) {
        let mut open: HashMap<_, _> = requests.iter().map(|(i, k)| (k.as_str(), *i)).collect();
        if let Some((key, _)) = &self.running {
            if open.remove(key.as_str()).is_none() {
                self.running = None;
            }
        }
        let mut next = VecDeque::new();
        if let Some(item) = requests.iter().find(|(ix, _)| Some(*ix) == first) {
            if open.remove(item.1.as_str()).is_some() {
                next.push_back(item.clone());
            }
        }
        for (_, key) in self.pending.drain(..) {
            if let Some(ix) = open.remove(key.as_str()) {
                next.push_back((ix, key));
            }
        }
        next.extend(
            requests
                .iter()
                .filter(|(_, key)| open.contains_key(key.as_str()))
                .cloned(),
        );
        self.pending = next;
    }
}

impl DiffView {
    /// A successful immutable commit read stays valid while expanded.
    /// A working file stays on screen until its replacement arrives.
    pub(super) fn schedule_cards(&mut self, poll: bool, cx: &mut Context<Self>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let visible = &self.expanded;
        self.loaded.retain(|key, _| visible.contains(key));
        self.rows.retain(|key, _| visible.contains(key));
        self.changes.retain(|key, _| visible.contains(key));
        self.docs.shown.retain(|key, _| visible.contains(key));
        self.merges.retain(|key, _| visible.contains(key));
        self.merge_editors.retain(|key, _| visible.contains(key));
        if self.repo.is_none() {
            self.rebuild(cx);
            return;
        }

        let queued: HashSet<_> = self
            .reads
            .pending
            .iter()
            .map(|(_, key)| key.as_str())
            .collect();
        let requests = self
            .sources
            .iter()
            .enumerate()
            .filter(|(_, s)| visible.contains(&s.key))
            .filter(|(_, s)| {
                let read = self.loaded.get(&s.key);
                read.is_none()
                    || queued.contains(s.key.as_str())
                    || poll && (s.entry.is_some() || read.is_some_and(Result::is_err))
                    || self
                        .reads
                        .running
                        .as_ref()
                        .is_some_and(|(k, _)| k == &s.key)
            })
            .map(|(i, s)| (i, s.key.clone()))
            .collect();
        self.reads
            .queue(requests, if poll { None } else { self.cursor });
        self.read_next(cx);
        cx.notify();
    }

    fn read_next(&mut self, cx: &mut Context<Self>) {
        if self.reads.running.is_some() {
            return;
        }
        let Some((ix, key)) = self.reads.pending.pop_front() else {
            return;
        };
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let read = match &self.sources[ix].entry {
            Some(entry) => CardRead::Live(entry.clone()),
            None => {
                let Some(cards) = &self.amend else { return };
                let Some(index) = cards.index(ix) else { return };
                CardRead::Committed(cards.diff.clone(), index)
            }
        };
        let current = key.clone();
        let task = cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_spawn(async move {
                    read.load(&repo)
                        .map_err(|e| format!("Cannot display diff: {e:#}"))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.reads.running = None;
                let here = if this.sources.get(ix).is_some_and(|s| s.key == key) {
                    Some(ix)
                } else {
                    this.sources.iter().position(|s| s.key == key)
                };
                // An unchanged status still needs a disk read, but not another
                // syntax pass, merge editor reconstruction or row layout.
                if let Some(ix) = here.filter(|_| {
                    this.expanded.contains(&key) && this.loaded.get(&key) != Some(&loaded)
                }) {
                    this.loaded.insert(key, loaded);
                    this.rebuild_card(ix, cx);
                    cx.notify();
                }
                this.read_next(cx);
            });
        });
        self.reads.running = Some((current, task));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_polls_deliver_the_other_files_before_repeating_the_first() {
        let files = |paths: &[&str]| {
            paths
                .iter()
                .enumerate()
                .map(|(i, k)| (i, k.to_string()))
                .collect::<Vec<_>>()
        };
        let mut reads = Reads::default();
        reads.queue(files(&["a", "b", "c"]), None);
        assert_eq!(reads.pending.pop_front(), Some((0, "a".to_owned())));
        reads.queue(files(&["x", "a", "b", "c"]), None);
        assert_eq!(reads.pending.pop_front(), Some((2, "b".to_owned())));
        reads.queue(files(&["a", "b", "c"]), None);
        assert_eq!(reads.pending.pop_front(), Some((2, "c".to_owned())));
        reads.queue(files(&["a", "c", "opened"]), Some(2));
        assert_eq!(
            reads.pending.into_iter().collect::<Vec<_>>(),
            vec![
                (2, "opened".to_owned()),
                (0, "a".to_owned()),
                (1, "c".to_owned())
            ]
        );
    }
}
