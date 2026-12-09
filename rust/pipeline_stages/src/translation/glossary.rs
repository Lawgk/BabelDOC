use std::collections::HashMap;

use aho_corasick::{AhoCorasick, AhoCorasickBuilder, MatchKind};

use crate::shared::layout_helper::unicode::{category_is, is_python_strip_whitespace};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlossaryEntry {
    pub source: String,
    pub target: String,
    pub target_language: Option<String>,
}

impl GlossaryEntry {
    pub fn new(source: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            target: target.into(),
            target_language: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Glossary {
    pub name: String,
    pub entries: Vec<GlossaryEntry>,
    matcher: Option<AhoCorasick>,
    /// One per automaton pattern, in pattern order.
    rules: Vec<MatchRule>,
}

/// How an automaton hit for one entry is accepted. The automaton matches the
/// case-folded source anywhere in the case-folded text; case and word
/// boundaries are checked per hit, on the text itself.
#[derive(Clone, Debug)]
struct MatchRule {
    entry: usize,
    /// The source with whitespace collapsed as in the matched text.
    pattern: Box<str>,
    /// An uppercase letter after the first character: "MAP", "iPhone".
    case_sensitive: bool,
    /// The edge is a Latin letter or digit, so the text must not continue
    /// a word on that side.
    left_boundary: bool,
    right_boundary: bool,
    /// The source ends in a Latin letter: "s" or "es" may follow it.
    plural: bool,
}

impl MatchRule {
    fn new(entry: usize, pattern: String) -> Option<Self> {
        let first = pattern.chars().next()?;
        let last = pattern.chars().next_back()?;
        Some(Self {
            entry,
            case_sensitive: pattern.chars().skip(1).any(char::is_uppercase),
            left_boundary: is_latin_letter_or_digit(first),
            right_boundary: is_latin_letter_or_digit(last),
            plural: is_latin_letter(last),
            pattern: pattern.into_boxed_str(),
        })
    }

    fn accepts(&self, text: &str, start: usize, end: usize) -> bool {
        let (Some(before), Some(found), Some(after)) =
            (text.get(..start), text.get(start..end), text.get(end..))
        else {
            return false;
        };
        if self.case_sensitive && found != &*self.pattern {
            return false;
        }
        if self.left_boundary && before.chars().next_back().is_some_and(is_word_char) {
            return false;
        }
        if !self.right_boundary || !starts_with_word_char(after) {
            return true;
        }
        self.plural
            && ["s", "es"].iter().any(|suffix| {
                after
                    .strip_prefix(suffix)
                    .is_some_and(|rest| !starts_with_word_char(rest))
            })
    }
}

/// A text as terms are found in it: whitespace runs collapsed as in the
/// sources, and its case fold, which the automaton searches.
struct MatchText {
    text: String,
    folded: String,
    /// (offset in `folded`, offset in `text`) where each character of `text`
    /// starts, then both lengths.
    starts: Vec<(usize, usize)>,
}

impl MatchText {
    fn new(text: &str) -> Self {
        let text = collapse_python_whitespace(text);
        let mut folded = String::with_capacity(text.len());
        let mut starts = Vec::with_capacity(text.len() + 1);
        for (offset, character) in text.char_indices() {
            starts.push((folded.len(), offset));
            folded.extend(fold_char(character));
        }
        starts.push((folded.len(), text.len()));
        Self {
            text,
            folded,
            starts,
        }
    }

    /// The span of `text` whose fold is `folded[start..end]`, unless an end
    /// falls inside the fold of a single character.
    fn span(&self, start: usize, end: usize) -> Option<(usize, usize)> {
        let find = |at: usize| {
            self.starts
                .binary_search_by_key(&at, |&(folded, _)| folded)
                .ok()
                .map(|index| self.starts[index].1)
        };
        Some((find(start)?, find(end)?))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GlossaryError {
    EmptyPattern,
    Matcher(String),
}

impl std::fmt::Display for GlossaryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyPattern => f.write_str("empty glossary source is not supported"),
            Self::Matcher(message) => f.write_str(message),
        }
    }
}
impl std::error::Error for GlossaryError {}

impl Glossary {
    pub fn new(
        name: impl Into<String>,
        entries: Vec<GlossaryEntry>,
    ) -> Result<Self, GlossaryError> {
        Self::new_with_source_spelling_votes(name, entries, false)
    }

    fn new_with_source_spelling_votes(
        name: impl Into<String>,
        entries: Vec<GlossaryEntry>,
        prefer_frequent_spelling: bool,
    ) -> Result<Self, GlossaryError> {
        let mut groups: Vec<Vec<(GlossaryEntry, usize)>> = Vec::new();
        let mut group_indices: HashMap<String, usize> = HashMap::new();
        for entry in entries {
            let normalized = normalize_source(&entry.source);
            if normalized.is_empty() {
                continue;
            }
            if let Some(index) = group_indices.get(&normalized).copied() {
                if !prefer_frequent_spelling {
                    continue;
                }
                let group = &mut groups[index];
                if let Some((_, count)) = group
                    .iter_mut()
                    .find(|(candidate, _)| candidate.source == entry.source)
                {
                    *count += 1;
                } else {
                    group.push((entry, 1));
                }
            } else {
                group_indices.insert(normalized, groups.len());
                groups.push(vec![(entry, 1)]);
            }
        }
        let mut unique = Vec::with_capacity(groups.len());
        for group in groups {
            if !prefer_frequent_spelling {
                unique.push(
                    group
                        .into_iter()
                        .next()
                        .expect("each normalized source group has an entry")
                        .0,
                );
                continue;
            }
            let mut selected = group[0].0.clone();
            let mut highest_count = group[0].1;
            for (entry, count) in group.into_iter().skip(1) {
                if count > highest_count
                    || (count == highest_count
                        && entry.source.chars().cmp(selected.source.chars()).is_lt())
                {
                    selected = entry;
                    highest_count = count;
                }
            }
            unique.push(selected);
        }
        let rules = unique
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                MatchRule::new(index, collapse_python_whitespace(&entry.source))
            })
            .collect::<Vec<_>>();
        let matcher = if rules.is_empty() {
            None
        } else {
            Some(
                AhoCorasickBuilder::new()
                    .match_kind(MatchKind::Standard)
                    .build(rules.iter().map(|rule| fold_case(&rule.pattern)))
                    .map_err(|error| GlossaryError::Matcher(error.to_string()))?,
            )
        };
        Ok(Self {
            name: name.into(),
            entries: unique,
            matcher,
            rules,
        })
    }

    pub fn active_entries_for_text(&self, text: &str) -> Vec<(String, String)> {
        let Some(matcher) = &self.matcher else {
            return Vec::new();
        };
        let text = MatchText::new(text);
        if text.folded.is_empty() {
            return Vec::new();
        }
        let mut seen = std::collections::HashSet::new();
        let mut active = Vec::new();
        for mat in matcher.find_overlapping_iter(text.folded.as_bytes()) {
            let rule = &self.rules[mat.pattern().as_usize()];
            if seen.contains(&rule.entry) {
                continue;
            }
            let Some((start, end)) = text.span(mat.start(), mat.end()) else {
                continue;
            };
            if !rule.accepts(&text.text, start, end) {
                continue;
            }
            seen.insert(rule.entry);
            let entry = &self.entries[rule.entry];
            active.push((entry.source.clone(), entry.target.clone()));
        }
        active
    }

    pub fn to_csv(&self) -> String {
        let mut out = String::from("source,target,tgt_lng\r\n");
        for entry in &self.entries {
            out.push_str(&csv_field(&entry.source));
            out.push(',');
            out.push_str(&csv_field(&entry.target));
            out.push(',');
            out.push_str(&csv_field(entry.target_language.as_deref().unwrap_or("")));
            out.push_str("\r\n");
        }
        out
    }
}

pub fn normalize_source(source: &str) -> String {
    collapse_python_whitespace(source.to_lowercase().as_str())
}

fn collapse_python_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.chars() {
        if is_python_strip_whitespace(ch) {
            if !out.is_empty() {
                pending_space = true;
            }
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(ch);
        }
    }
    out
}

/// Case folding for matching: lowercase, with final sigma folded to sigma.
fn fold_char(character: char) -> impl Iterator<Item = char> {
    character
        .to_lowercase()
        .map(|lower| if lower == 'ς' { 'σ' } else { lower })
}

fn fold_case(text: &str) -> String {
    text.chars().flat_map(fold_char).collect()
}

fn starts_with_word_char(text: &str) -> bool {
    text.chars().next().is_some_and(is_word_char)
}

/// Whether a character next to a Latin-edged term continues the word: a
/// letter, digit or combining mark. Han, kana, Thai and other scripts written
/// without spaces, and Hangul, whose particles attach to the word before
/// them, sit right against Latin words and do not.
fn is_word_char(character: char) -> bool {
    !is_unspaced_script(character) && (character.is_alphanumeric() || category_is(character, "Mn"))
}

fn is_unspaced_script(character: char) -> bool {
    matches!(
        character as u32,
        0x0E00..=0x0EFF // Thai, Lao
            | 0x0F00..=0x0FFF // Tibetan
            | 0x1000..=0x109F // Myanmar
            | 0x1100..=0x11FF // Hangul Jamo
            | 0x1780..=0x17FF // Khmer
            | 0x19E0..=0x19FF // Khmer symbols
            | 0x2E80..=0x2FDF // CJK and Kangxi radicals
            | 0x3000..=0x30FF // CJK symbols, hiragana, katakana
            | 0x3100..=0x31FF // Bopomofo, Hangul compatibility Jamo, kana extensions
            | 0x3400..=0x4DBF // CJK extension A
            | 0x4E00..=0x9FFF // CJK unified ideographs
            | 0xA000..=0xA4CF // Yi
            | 0xA960..=0xA97F // Hangul Jamo extended A
            | 0xA9E0..=0xA9FF // Myanmar extended B
            | 0xAA60..=0xAA7F // Myanmar extended A
            | 0xAC00..=0xD7FF // Hangul syllables, Jamo extended B
            | 0xF900..=0xFAFF // CJK compatibility ideographs
            | 0xFF66..=0xFFDC // halfwidth katakana and Hangul
            | 0x1B000..=0x1B16F // kana supplement and extensions
            | 0x20000..=0x323AF // CJK extensions B and later
    )
}

fn is_latin_letter_or_digit(character: char) -> bool {
    character.is_ascii_digit()
        || ('\u{FF10}'..='\u{FF19}').contains(&character)
        || is_latin_letter(character)
}

fn is_latin_letter(character: char) -> bool {
    character.is_alphabetic()
        && matches!(
            character as u32,
            0x41..=0x5A
                | 0x61..=0x7A
                | 0xAA
                | 0xBA
                | 0xC0..=0x24F // Latin-1 letters, extended A and B
                | 0x250..=0x2AF // IPA extensions
                | 0x1D00..=0x1DBF // phonetic extensions
                | 0x1E00..=0x1EFF // Latin extended additional
                | 0x2C60..=0x2C7F // Latin extended C
                | 0xA720..=0xA7FF // Latin extended D
                | 0xAB30..=0xAB6F // Latin extended E
                | 0xFB00..=0xFB06 // Latin ligatures
                | 0xFF21..=0xFF3A // fullwidth Latin
                | 0xFF41..=0xFF5A
        )
}

fn csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let mut out = String::with_capacity(field.len() + 2);
        out.push('"');
        for ch in field.chars() {
            if ch == '"' {
                out.push('"');
            }
            out.push(ch);
        }
        out.push('"');
        out
    } else {
        field.to_owned()
    }
}

/// Preserves insertion-ordered source groups and chooses the codepoint-smallest tied target.
pub fn finalize_terms(
    name: impl Into<String>,
    raw_terms: &[(String, String)],
) -> Result<Option<Glossary>, GlossaryError> {
    if raw_terms.is_empty() {
        return Ok(None);
    }
    let mut source_indices: HashMap<&str, usize> = HashMap::new();
    let mut groups: Vec<(&str, usize, Vec<(&str, usize)>)> = Vec::new();
    for (source, target) in raw_terms {
        let index = if let Some(index) = source_indices.get(source.as_str()) {
            *index
        } else {
            let index = groups.len();
            source_indices.insert(source, index);
            groups.push((source, 0, Vec::new()));
            index
        };
        let group = &mut groups[index];
        group.1 += 1;
        let targets = &mut group.2;
        if let Some((_, count)) = targets
            .iter_mut()
            .find(|(candidate, _)| *candidate == target)
        {
            *count += 1;
        } else {
            targets.push((target, 1));
        }
    }
    let mut entries = Vec::with_capacity(raw_terms.len());
    for (source, source_count, targets) in groups {
        let mut targets = targets.into_iter();
        let (mut target, mut best_count) = targets.next().expect("each source group has a target");
        for (candidate, count) in targets {
            if count > best_count
                || (count == best_count && candidate.chars().cmp(target.chars()).is_lt())
            {
                target = candidate;
                best_count = count;
            }
        }
        for _ in 0..source_count {
            entries.push(GlossaryEntry::new(source, target));
        }
    }
    Glossary::new_with_source_spelling_votes(name, entries, true).map(Some)
}

#[cfg(test)]
mod glossary_tests;
