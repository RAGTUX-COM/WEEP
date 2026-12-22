//! Big slices, arrays and maps in pages (the Go pack, rung 4), for an
//! adapter that loads only a few of a container's children unless asked
//! for a range. Delve loads 64 elements of a slice and 64 pairs of a map
//! (its `DefaultLoadConfig`, fixed: `dlvLoadConfig` was VS Code Go's old
//! adapter's and `dlv dap` takes none), and tells a client that pages
//! (`supportsVariablePaging`) each container's length as
//! `indexedVariables`; a `variables` request with `filter: "indexed"`,
//! `start` and `count` then loads any range.
//!
//! The owner sees a plain tree (the Debug tool knows nothing of paging):
//! a container's children are its named ones (Delve's `len()` of a map,
//! `string()` of a `[]byte`) and then its elements, all of them when there
//! are at most [`CHUNK`], else ranges of them (`[0…99]`, `[100…199]`, …;
//! ranges of ranges past `CHUNK` × `CHUNK`), as VS Code shows them. A
//! range is a reference of the client's own ([`SYNTHETIC`] and up), never
//! sent to the adapter as it is.

use crate::Variable;
use serde_json::Value;
use std::collections::HashMap;

/// The most children shown under one node before they go in ranges
/// (VS Code's 100; estimate for WEEP).
pub(crate) const CHUNK: i64 = 100;

/// The client's own references, for ranges: far above Delve's (counted up
/// from 1000 at each stop), below the session tree's bits (`tree.rs`).
const SYNTHETIC: i64 = 1 << 36;

/// What a `variables` request for a reference becomes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Asked as it is.
    Plain,
    /// A container of `count` elements: its named children, then its
    /// elements or their ranges.
    Container { count: i64 },
    /// A range of ranges, answered by the client.
    Ranges(Vec<Variable>),
    /// A range of elements of the adapter's reference `real`.
    Slice { real: i64, start: i64, count: i64 },
}

/// The containers and ranges since the last stop.
#[derive(Default)]
pub(crate) struct Pages {
    /// Each reference's element count, as the adapter said.
    counts: HashMap<i64, i64>,
    /// Each range by its reference above [`SYNTHETIC`]: the container,
    /// the first element and how many.
    ranges: Vec<(i64, i64, i64)>,
}

impl Pages {
    /// A stop: the adapter's references are new.
    pub fn clear(&mut self) {
        self.counts.clear();
        self.ranges.clear();
    }

    /// A variable or an evaluation's answer: its element count, when it
    /// has elements.
    pub fn note(&mut self, v: &Value) {
        let reference = v.get("variablesReference").and_then(Value::as_i64);
        let count = v.get("indexedVariables").and_then(Value::as_i64);
        if let (Some(reference), Some(count)) = (reference, count) {
            if reference > 0 && count > 0 {
                self.counts.insert(reference, count);
            }
        }
    }

    /// Every variable of a `variables` answer.
    pub fn note_all(&mut self, body: &Value) {
        for v in body
            .get("variables")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            self.note(v);
        }
    }

    pub fn plan(&mut self, reference: i64) -> Plan {
        if reference >= SYNTHETIC {
            let Some(&(real, start, count)) = self.ranges.get((reference - SYNTHETIC) as usize)
            else {
                return Plan::Plain;
            };
            if count > CHUNK {
                return Plan::Ranges(self.ranges(real, start, count));
            }
            return Plan::Slice { real, start, count };
        }
        match self.counts.get(&reference) {
            Some(&count) => Plan::Container { count },
            None => Plan::Plain,
        }
    }

    /// The ranges `count` elements of `real` from `start` are shown in.
    pub fn ranges(&mut self, real: i64, start: i64, count: i64) -> Vec<Variable> {
        let span = span(count);
        let mut out = Vec::new();
        let mut at = start;
        while at < start + count {
            let n = span.min(start + count - at);
            self.ranges.push((real, at, n));
            out.push(Variable {
                name: format!("[{}…{}]", at, at + n - 1),
                value: String::new(),
                type_name: None,
                variables_reference: SYNTHETIC + self.ranges.len() as i64 - 1,
                evaluate_name: None,
            });
            at += n;
        }
        out
    }
}

/// How many elements each range of `count` holds: [`CHUNK`], or its
/// power that leaves at most `CHUNK` ranges.
fn span(count: i64) -> i64 {
    let mut span = CHUNK;
    while count > span.saturating_mul(CHUNK) {
        span = span.saturating_mul(CHUNK);
    }
    span
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_big_container_is_shown_in_ranges() {
        let mut pages = Pages::default();
        pages.note_all(&json!({"variables": [
            {"name": "big", "variablesReference": 1001, "indexedVariables": 1000},
            {"name": "m", "variablesReference": 1002, "indexedVariables": 30, "namedVariables": 1},
            {"name": "n", "variablesReference": 0},
            {"name": "p", "variablesReference": 1003}
        ]}));
        assert_eq!(pages.plan(1003), Plan::Plain);
        assert_eq!(pages.plan(1002), Plan::Container { count: 30 });
        assert_eq!(pages.plan(1001), Plan::Container { count: 1000 });
        let ranges = pages.ranges(1001, 0, 1000);
        assert_eq!(ranges.len(), 10);
        assert_eq!(ranges[0].name, "[0…99]");
        assert_eq!(ranges[9].name, "[900…999]");
        assert_eq!(
            pages.plan(ranges[9].variables_reference),
            Plan::Slice {
                real: 1001,
                start: 900,
                count: 100
            }
        );
        // A stop forgets them.
        pages.clear();
        assert_eq!(pages.plan(1001), Plan::Plain);
        assert_eq!(pages.plan(ranges[0].variables_reference), Plan::Plain);
    }

    #[test]
    fn a_huge_container_has_ranges_of_ranges() {
        assert_eq!(span(100), 100);
        assert_eq!(span(10_000), 100);
        assert_eq!(span(10_001), 10_000);
        assert_eq!(span(2_000_000), 1_000_000);
        let mut pages = Pages::default();
        let top = pages.ranges(7, 0, 25_050);
        assert_eq!(top.len(), 3);
        assert_eq!(top[2].name, "[20000…25049]");
        let Plan::Ranges(inner) = pages.plan(top[2].variables_reference) else {
            panic!("ranges");
        };
        assert_eq!(inner.len(), 51);
        assert_eq!(inner[50].name, "[25000…25049]");
        assert_eq!(
            pages.plan(inner[50].variables_reference),
            Plan::Slice {
                real: 7,
                start: 25_000,
                count: 50
            }
        );
    }
}
