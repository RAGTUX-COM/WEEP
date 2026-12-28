use regex::{Regex, RegexBuilder};

#[derive(Clone, Debug)]
pub(super) struct FileMask {
    include: Option<Regex>,
    exclude: Option<Regex>,
}

const INVALID: &str = "Invalid file mask";

impl FileMask {
    pub fn new(mask: &str) -> Result<Self, &'static str> {
        let mut include = Vec::new();
        let mut exclude = Vec::new();
        let mut in_braces = false;
        let patterns = mask.split(|ch| {
            match ch {
                '{' => in_braces = true,
                '}' => in_braces = false,
                _ => {}
            }
            ch == ',' && !in_braces
        });
        for pattern in patterns.map(str::trim).filter(|p| !p.is_empty()) {
            if let Some(negative) = pattern.strip_prefix('!') {
                exclude.push(glob(negative.trim())?);
            } else {
                include.push(glob(pattern)?);
            }
        }
        if include.is_empty() && exclude.is_empty() && !mask.trim().is_empty() {
            return Err(INVALID);
        }
        let compile = |patterns: Vec<String>| {
            if patterns.is_empty() {
                return Ok(None);
            }
            RegexBuilder::new(&format!(r"\A(?:{})\z", patterns.join("|")))
                .case_insensitive(true)
                .dot_matches_new_line(true)
                .build()
                .map(Some)
                .map_err(|_| INVALID)
        };
        Ok(Self {
            include: compile(include)?,
            exclude: compile(exclude)?,
        })
    }

    pub fn matches(&self, path: &str) -> bool {
        self.include.as_ref().is_none_or(|re| re.is_match(path))
            && !self.exclude.as_ref().is_some_and(|re| re.is_match(path))
    }
}

/// A name matches in any folder. A pattern with a slash starts at the
/// selected folder. Use Unicode regexes so `?` counts a character, not a byte.
fn glob(pattern: &str) -> Result<String, &'static str> {
    let glob = pattern.replace('\\', "/");
    let mut out = String::new();
    if !glob.contains('/') {
        out.push_str("(?:.*/)?");
    }
    let glob = glob
        .strip_prefix("./")
        .or_else(|| glob.strip_prefix('/'))
        .unwrap_or(&glob);
    if glob.is_empty() {
        return Err(INVALID);
    }
    let mut chars = glob.chars().peekable();
    let mut choice = None;
    while let Some(ch) = chars.next() {
        match ch {
            '*' if chars.next_if_eq(&'*').is_some() => {
                if chars.next_if_eq(&'/').is_some() {
                    out.push_str("(?:.*/)?");
                } else {
                    out.push_str(".*");
                }
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            '{' if choice.is_none() => {
                out.push_str("(?:");
                choice = Some(out.len());
            }
            '}' | ',' if choice.is_some() => {
                if choice == Some(out.len()) {
                    return Err(INVALID);
                }
                if ch == '}' {
                    out.push(')');
                    choice = None;
                } else {
                    out.push('|');
                    choice = Some(out.len());
                    while chars.peek().is_some_and(|ch| ch.is_whitespace()) {
                        chars.next();
                    }
                }
            }
            '{' | '}' => return Err(INVALID),
            c => out.push_str(&regex::escape(&c.to_string())),
        }
    }
    if choice.is_some() {
        return Err(INVALID);
    }
    if glob.ends_with('/') {
        out.push_str(".*");
    }
    Ok(out)
}
