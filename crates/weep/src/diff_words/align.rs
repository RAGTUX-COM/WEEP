pub(super) fn separator(c: char) -> bool {
    !c.is_alphanumeric() && c != '_'
}

fn words(text: &str) -> Vec<&str> {
    let mut parts: Vec<_> = text.split(separator).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        parts.push(text.trim());
    }
    parts
}

fn similarity(a: &[&str], b: &[&str]) -> (usize, usize) {
    let mut pairs = a.iter().zip(b);
    let prefix = pairs.by_ref().take_while(|(l, r)| l == r).count();
    let shared = prefix + pairs.filter(|(l, r)| l == r).count();
    if a.len() == b.len() {
        return (prefix, shared);
    }
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(l, r)| l == r)
        .count();
    (prefix, suffix.max(shared))
}

pub(super) fn pair(short: &[&str], long: &[&str]) -> Vec<usize> {
    const MAX_PAIRS: usize = 256 * 1024;
    assert!(short.len() <= long.len());
    if short.is_empty() || short.len() == long.len() {
        return (0..short.len()).collect();
    }
    let short: Vec<_> = short.iter().map(|line| words(line)).collect();
    let long: Vec<_> = long.iter().map(|line| words(line)).collect();
    let mut pairs = vec![0; short.len()];
    let width = long.len() - short.len() + 1;
    if short.len().saturating_mul(width) > MAX_PAIRS {
        split(&short, &long, 0, &mut pairs);
    } else {
        align_offsets(&short, &long, 0, 1, &mut pairs);
    }
    pairs
}

fn align_offsets(
    short: &[Vec<&str>],
    long: &[Vec<&str>],
    start: usize,
    step: usize,
    pairs: &mut [usize],
) {
    let count = short.len();
    let width = (long.len() - count) / step + 1;
    let mut best = vec![(0, 0); width];
    let mut skip = vec![false; count * width];
    for (i, line) in short.iter().enumerate() {
        for j in 0..width {
            let (prefix, shared) = similarity(line, &long[i + j * step]);
            best[j].0 += prefix;
            best[j].1 += shared;
            if j > 0 && best[j - 1] >= best[j] {
                best[j] = best[j - 1];
                skip[i * width + j] = true;
            }
        }
    }

    let mut j = width - 1;
    for i in (0..count).rev() {
        while skip[i * width + j] {
            j -= 1;
        }
        pairs[i] = start + i + j * step;
    }
}

fn split(short: &[Vec<&str>], long: &[Vec<&str>], start: usize, pairs: &mut [usize]) {
    if short.is_empty() || short.len() == long.len() {
        for (i, pair) in pairs.iter_mut().enumerate() {
            *pair = start + i;
        }
        return;
    }
    let mid = short.len() / 2;
    let Some((i, j)) = [mid, mid / 2, mid + mid / 2]
        .into_iter()
        .find_map(|i| anchor(short, long, i))
    else {
        return align_offsets(short, long, start, long.len() - short.len(), pairs);
    };
    split(&short[..i], &long[..j], start, &mut pairs[..i]);
    pairs[i] = start + j;
    split(
        &short[i + 1..],
        &long[j + 1..],
        start + j + 1,
        &mut pairs[i + 1..],
    );
}

fn anchor(short: &[Vec<&str>], long: &[Vec<&str>], i: usize) -> Option<(usize, usize)> {
    let extra = long.len() - short.len();
    let score = |line: &[&str]| similarity(&short[i], line);
    let mut threshold = (0, 0);
    let mut unique = None;
    for (gap, line) in long[i..=i + extra].iter().enumerate() {
        let current = score(line);
        if current >= threshold {
            unique = (current > threshold).then_some(i + gap);
            threshold = current;
        }
    }
    if threshold == (0, 0) {
        return None;
    }
    if threshold.0 > 1 {
        let prefix = &short[i][..threshold.0 - 1];
        let occurrences =
            |lines: &[Vec<&str>]| lines.iter().filter(|line| line.starts_with(prefix)).count();
        if occurrences(short) == occurrences(long) {
            threshold = (prefix.len(), 0);
            unique = None;
        }
    }
    if let Some(j) = unique {
        return Some((i, j));
    }
    let mut matches = (i..=i + extra).filter(|&j| score(&long[j]) >= threshold);
    let first = matches.next()?;
    let prior = |lines: &[Vec<&str>]| {
        lines[..i]
            .iter()
            .filter(|line| score(line) >= threshold)
            .count()
    };
    let rank = prior(short).saturating_sub(prior(long));
    Some((i, matches.take(rank).last().unwrap_or(first)))
}

#[cfg(test)]
mod tests {
    use super::pair;

    #[test]
    fn unrelated_middle_rows_do_not_move_the_whole_block() {
        let mut old = ["check(old, id)"; 512];
        old[224..288].fill("remove();");
        let mut new = ["log();"; 1536];
        new[512..1024].fill("check(new, id)");
        new[736..800].fill("replace();");
        assert_eq!(pair(&old, &new), (512..1024).collect::<Vec<_>>());
    }

    #[test]
    fn a_leading_insertion_stays_at_the_top_when_only_the_ends_match() {
        let mut old = ["before"; 512];
        old[0] = "open(1)";
        old[511] = "close(1)";
        let mut new = ["after"; 1024];
        new[512] = "open(2)";
        new[1023] = "close(2)";
        assert_eq!(pair(&old, &new), (512..1024).collect::<Vec<_>>());
    }

    #[test]
    fn recurring_values_do_not_override_the_order_of_declarations() {
        let old = ["let price = 1 * cents;", "let price = 2 * cents;"].repeat(300);
        let mut new = vec!["let tax = 1;"; 500];
        new.extend(["let price = 2 * usd;", "let price = 1 * usd;"].repeat(300));
        assert_eq!(pair(&old, &new), (500..1100).collect::<Vec<_>>());
    }

    #[test]
    fn changed_names_can_still_share_a_suffix() {
        let mut old = Vec::new();
        let mut new = Vec::new();
        let mut expected = Vec::new();
        for i in 0..1000 {
            old.push(format!("load(item_{i});"));
            if i % 3 == 0 {
                new.push("report(event);".to_owned());
            }
            expected.push(new.len());
            new.push(format!("read(cache, item_{i});"));
        }
        let old: Vec<_> = old.iter().map(String::as_str).collect();
        let new: Vec<_> = new.iter().map(String::as_str).collect();
        assert_eq!(pair(&old, &new), expected);
    }
}
