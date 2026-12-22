//! The parse tables of a tree-sitter `parser.c` written compact.
//!
//! tree-sitter's generator writes a state with many actions ("large", more
//! than 64 here) as a full row of the table, a `uint16_t` for every symbol
//! of the grammar, and every other state in the "small" form: groups of
//! symbols that share an action. The runtime reads either for any state at
//! or past `LARGE_STATE_COUNT` (`ts_language_lookup`), so moving states
//! into the small form changes no parse, only the table's size and the time
//! a lookup in a long state takes (it walks the state's groups). SQL's
//! grammar has 6,237 large states of 820 symbols, some 10 MB of rows that
//! are mostly zeros; in the small form they are some 1.3 MB.
//!
//! States 0 (the error state) and 1 (the start) stay rows, as the generator
//! always keeps them. The rest of the file is copied as it is, with the
//! small table's offsets moved past the states put in front of it.

/// A large state's entries: (symbol, value) in the file's order.
type Entries<'a> = Vec<(&'a str, &'a str)>;

/// The states kept as rows.
const KEEP: usize = 2;

/// `parser.c` with every large state but the first [`KEEP`] in the small
/// form; an error where the text is not laid out as tree-sitter 0.25's
/// generator writes it.
pub fn compact(parser: &str) -> Result<String, String> {
    let lines: Vec<&str> = parser.lines().collect();
    let find = |prefix: &str| {
        lines
            .iter()
            .position(|line| line.starts_with(prefix))
            .ok_or_else(|| format!("no line starting {prefix:?}"))
    };
    let end_of = |start: usize| {
        (start..lines.len())
            .find(|&i| lines[i] == "};")
            .ok_or_else(|| format!("the table at line {} has no end", start + 1))
    };
    let count_line = find("#define LARGE_STATE_COUNT ")?;
    let large_count: usize = lines[count_line]["#define LARGE_STATE_COUNT ".len()..]
        .trim()
        .parse()
        .map_err(|_| "LARGE_STATE_COUNT is no number".to_string())?;
    let large_start =
        find("static const uint16_t ts_parse_table[LARGE_STATE_COUNT][SYMBOL_COUNT] = {")?;
    let large_end = end_of(large_start)?;
    let small_start = find("static const uint16_t ts_small_parse_table[] = {")?;
    let small_end = end_of(small_start)?;
    let map_start = find("static const uint32_t ts_small_parse_table_map[] = {")?;
    let map_end = end_of(map_start)?;
    if !(large_end < small_start && small_end < map_start) {
        return Err("the tables are not in the generator's order".into());
    }

    // The large states: each a list of (symbol, value), in the file's order.
    let mut states: Vec<(usize, Entries)> = Vec::new();
    let mut i = large_start + 1;
    while i < large_end {
        let line = lines[i];
        let head = line
            .trim()
            .strip_suffix("] = {")
            .and_then(|head| head.strip_prefix('['))
            .ok_or_else(|| format!("line {}: no state's start", i + 1))?;
        let id: usize = head
            .strip_prefix("STATE(")
            .and_then(|id| id.strip_suffix(')'))
            .unwrap_or(head)
            .parse()
            .map_err(|_| format!("line {}: no state's number", i + 1))?;
        let first = i;
        let mut entries = Vec::new();
        i += 1;
        while lines[i].trim() != "}," {
            let entry = lines[i].trim();
            let (symbol, value) = entry
                .strip_prefix('[')
                .and_then(|entry| entry.split_once("] = "))
                .ok_or_else(|| format!("line {}: no entry", i + 1))?;
            let value = value
                .strip_suffix(',')
                .ok_or_else(|| format!("line {}: no entry", i + 1))?;
            entries.push((symbol, value));
            i += 1;
        }
        i += 1;
        if id != states.len() {
            return Err(format!("state {id} is out of order"));
        }
        states.push((first, entries));
    }
    if states.len() != large_count {
        return Err(format!(
            "{} large states where LARGE_STATE_COUNT is {large_count}",
            states.len()
        ));
    }
    if large_count <= KEEP {
        return Ok(parser.to_string());
    }

    // The moved states in the small form, and where each starts.
    let mut moved = String::new();
    let mut offsets = Vec::new();
    let mut length = 0usize;
    for (id, (_, entries)) in states.iter().enumerate().skip(KEEP) {
        let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
        for (symbol, value) in entries {
            match groups.iter_mut().find(|(v, _)| v == value) {
                Some((_, symbols)) => symbols.push(symbol),
                None => groups.push((value, vec![symbol])),
            }
        }
        offsets.push((id, length));
        moved.push_str(&format!("  [{length}] = {},\n", groups.len()));
        length += 1;
        for (value, symbols) in &groups {
            moved.push_str(&format!("    {value}, {},\n", symbols.len()));
            for symbol in symbols {
                moved.push_str(&format!("      {symbol},\n"));
            }
            length += 2 + symbols.len();
        }
    }

    let mut out = String::with_capacity(parser.len());
    let mut push = |line: &str| {
        out.push_str(line);
        out.push('\n');
    };
    for line in &lines[..count_line] {
        push(line);
    }
    push(&format!("#define LARGE_STATE_COUNT {KEEP}"));
    for line in &lines[count_line + 1..=large_start] {
        push(line);
    }
    let kept_end = states[KEEP].0;
    for line in &lines[large_start + 1..kept_end] {
        push(line);
    }
    for line in &lines[large_end..=small_start] {
        push(line);
    }
    push(moved.trim_end_matches('\n'));
    for (n, line) in lines[small_start + 1..small_end].iter().enumerate() {
        match shifted_designator(line, length) {
            Some(line) => push(&line),
            None if line.trim_start().starts_with('[') => {
                return Err(format!("line {}: no offset", small_start + 2 + n));
            }
            None => push(line),
        }
    }
    for line in &lines[small_end..=map_start] {
        push(line);
    }
    for (id, offset) in &offsets {
        push(&format!("  [SMALL_STATE({id})] = {offset},"));
    }
    for (n, line) in lines[map_start + 1..map_end].iter().enumerate() {
        let shifted = line
            .trim()
            .strip_suffix(',')
            .and_then(|entry| entry.split_once("] = "))
            .and_then(|(head, value)| Some((head, value.parse::<usize>().ok()?)))
            .ok_or_else(|| format!("line {}: no offset", map_start + 2 + n))?;
        push(&format!("  {}] = {},", shifted.0, shifted.1 + length));
    }
    for line in &lines[map_end..] {
        push(line);
    }
    Ok(out)
}

/// A small state's first line, `  [<offset>] = <groups>,`, with the offset
/// moved on by `by`.
fn shifted_designator(line: &str, by: usize) -> Option<String> {
    let rest = line.strip_prefix("  [")?;
    let (offset, rest) = rest.split_once(']')?;
    let offset: usize = offset.parse().ok()?;
    Some(format!("  [{}]{rest}", offset + by))
}
