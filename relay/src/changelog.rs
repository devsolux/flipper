//! Picks the release notes of one version out of CHANGELOG.md. Only `build.rs` runs this, so the
//! program contains the notes of its own version and no other part of the file.
use crate::notes::{Block, Kind, Notes, Span};
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
use std::ops::Range;

/// The notes under the heading `## [version] - YYYY-MM-DD`, whose date may be missing. The error says
/// why there are none; another version never takes their place.
pub fn select(markdown: &str, version: &str) -> Result<Notes, String> {
    // The parser needs the whole file, because a link can be defined anywhere in it.
    let events: Vec<Event> = Parser::new(markdown).collect();
    let mut found = sections(&events).into_iter().filter_map(|section| {
        let (name, rest) = split_title(&section.title);
        (section.level == HeadingLevel::H2 && name == version)
            .then(|| (rest.to_owned(), section.body))
    });
    let (rest, body) = found
        .next()
        .ok_or_else(|| format!("{version} has no section"))?;
    if found.next().is_some() {
        return Err(format!("{version} has more than one section"));
    }
    let date = match rest.strip_prefix("- ").map(str::trim) {
        Some(date) if is_date(date) => Some(date.to_owned()),
        None if rest.is_empty() => None,
        _ => return Err(format!("the heading of {version} ends with {rest:?}")),
    };
    let blocks = blocks(&events[body]);
    if blocks.is_empty() {
        return Err(format!("the section of {version} is empty"));
    }
    Ok(Notes {
        version: version.to_owned(),
        date,
        blocks,
    })
}

/// What stands between a first or second level heading and the next one.
struct Section {
    level: HeadingLevel,
    title: String,
    body: Range<usize>,
}

/// Headings inside of a quotation, a list or a code block start no section.
fn sections(events: &[Event]) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut depth = 0;
    let mut in_title = false;
    for (index, event) in events.iter().enumerate() {
        match event {
            Event::Start(tag) => {
                if depth == 0
                    && let Tag::Heading { level, .. } = tag
                    && *level <= HeadingLevel::H2
                {
                    if let Some(previous) = sections.last_mut() {
                        previous.body.end = index;
                    }
                    sections.push(Section {
                        level: *level,
                        title: String::new(),
                        body: events.len()..events.len(),
                    });
                    in_title = true;
                }
                depth += 1;
            }
            Event::End(_) => {
                depth -= 1;
                if depth == 0 && in_title {
                    in_title = false;
                    if let Some(section) = sections.last_mut() {
                        section.body.start = index + 1;
                    }
                }
            }
            Event::Text(text) | Event::Code(text) if in_title => {
                if let Some(section) = sections.last_mut() {
                    section.title.push_str(text);
                }
            }
            _ => {}
        }
    }
    sections
}

/// The version in a title, and the rest of it. A version that is a link has already lost its brackets.
fn split_title(title: &str) -> (&str, &str) {
    let title = title.trim();
    let (name, rest) = title.split_once(char::is_whitespace).unwrap_or((title, ""));
    let name = name
        .strip_prefix('[')
        .and_then(|name| name.strip_suffix(']'))
        .unwrap_or(name);
    (name, rest.trim())
}

fn is_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let number = |part: &str, length, range: std::ops::RangeInclusive<u32>| {
        part.len() == length
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse().is_ok_and(|number| range.contains(&number))
    };
    matches!(parts[..], [year, month, day]
        if number(year, 4, 0..=9999) && number(month, 2, 1..=12) && number(day, 2, 1..=31))
}

/// Links and pictures keep their text only, and HTML is left out.
fn blocks(events: &[Event]) -> Vec<Block> {
    let mut writer = Writer::default();
    for event in events {
        match event {
            Event::Start(tag) => match tag {
                Tag::Strong => writer.style.bold = true,
                Tag::Emphasis => writer.style.italic = true,
                Tag::Link { .. } | Tag::Image { .. } => {}
                block => {
                    // The text of an item ends where a list inside of it begins.
                    writer.finish(Kind::Text);
                    match block {
                        Tag::List(first) => writer.lists.push(*first),
                        Tag::BlockQuote(_) => writer.quotes += 1,
                        Tag::Item => writer.start_item(),
                        _ => {}
                    }
                }
            },
            Event::End(tag) => match tag {
                TagEnd::Strong => writer.style.bold = false,
                TagEnd::Emphasis => writer.style.italic = false,
                TagEnd::Link | TagEnd::Image => {}
                TagEnd::Heading(_) => writer.finish(Kind::Heading),
                TagEnd::CodeBlock => writer.finish(Kind::Code),
                block => {
                    writer.finish(Kind::Text);
                    match block {
                        TagEnd::List(_) => {
                            writer.lists.pop();
                        }
                        TagEnd::BlockQuote(_) => writer.quotes -= 1,
                        TagEnd::Item => writer.marker = None,
                        _ => {}
                    }
                }
            },
            Event::Text(text) => writer.write(text, false),
            Event::Code(text) => writer.write(text, true),
            Event::SoftBreak => writer.write(" ", false),
            Event::HardBreak => writer.write("\n", false),
            _ => {}
        }
    }
    writer.blocks
}

#[derive(Default)]
struct Writer {
    blocks: Vec<Block>,
    /// The next number of each open list, or nothing for one with bullets.
    lists: Vec<Option<u64>>,
    quotes: usize,
    marker: Option<String>,
    /// How the next text looks. Its own text stays empty.
    style: Span,
    spans: Vec<Span>,
}

impl Writer {
    fn start_item(&mut self) {
        self.marker = Some(match self.lists.last_mut() {
            Some(Some(number)) => {
                let marker = format!("{number}.");
                *number += 1;
                marker
            }
            _ => "•".to_owned(),
        });
    }

    fn write(&mut self, text: &str, code: bool) {
        let style = Span {
            code,
            ..self.style.clone()
        };
        match self.spans.last_mut() {
            Some(last)
                if (last.bold, last.italic, last.code) == (style.bold, style.italic, code) =>
            {
                last.text.push_str(text);
            }
            _ => self.spans.push(Span {
                text: text.to_owned(),
                ..style
            }),
        }
    }

    fn finish(&mut self, kind: Kind) {
        let mut spans = std::mem::take(&mut self.spans);
        if let Some(last) = spans.last_mut() {
            last.text.truncate(last.text.trim_end().len());
        }
        if spans.iter().all(|span| span.text.trim().is_empty()) {
            return;
        }
        self.blocks.push(Block {
            kind,
            depth: self.lists.len() + self.quotes,
            marker: self.marker.take(),
            spans,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HISTORY: &str = "\
# Changelog

Introduction with a [guide](https://example.invalid/guide).

## [Unreleased]

- marker-unreleased

## [1.10.0] - 2026-03-01

- marker-1.10.0

## [1.9.0] - 2026-02-01

### Added

- First, see [the design](https://private.invalid/design) and [the plan][plan].

### Fixed

- Second in `code`.

## [1.8.0] - 2026-01-01

- marker-1.8.0
";
    /// Private links, as many changelogs have them at their end.
    const LINKS: &str = "
[plan]: https://private.invalid/plan
[Unreleased]: https://private.invalid/compare/v1.10.0...HEAD
[1.10.0]: https://private.invalid/compare/v1.9.0...v1.10.0
[1.9.0]: https://private.invalid/compare/v1.8.0...v1.9.0
[1.8.0]: https://private.invalid/releases/v1.8.0
";

    fn text(notes: &Notes) -> Vec<String> {
        let block = |block: &Block| {
            let text: String = block.spans.iter().map(|span| &*span.text).collect();
            match &block.marker {
                Some(marker) => format!("{}{marker} {text}", "  ".repeat(block.depth - 1)),
                None => format!("{}{text}", "  ".repeat(block.depth)),
            }
        };
        notes.blocks.iter().map(block).collect()
    }

    fn select_text(markdown: &str, version: &str) -> Vec<String> {
        text(&select(markdown, version).unwrap())
    }

    #[test]
    fn only_the_running_version_is_bundled_with_and_without_link_definitions() {
        for (file, plan) in [
            (HISTORY.to_owned(), "[the plan][plan]"),
            (format!("{HISTORY}{LINKS}"), "the plan"),
        ] {
            let notes = select(&file, "1.9.0").unwrap();
            assert_eq!(notes.date.as_deref(), Some("2026-02-01"));
            assert_eq!(
                text(&notes),
                [
                    "Added",
                    &format!("• First, see the design and {plan}."),
                    "Fixed",
                    "• Second in code."
                ]
            );
            let bundle = serde_json::to_string(&notes).unwrap();
            for other in ["marker-", "invalid", "http", "Unreleased", "1.10.0", "1.8"] {
                assert!(!bundle.contains(other), "{other} in {bundle}");
            }
        }
    }

    #[test]
    fn the_version_decides_and_nothing_replaces_a_missing_one() {
        for version in ["1.10.0", "1.8.0"] {
            assert_eq!(
                select_text(HISTORY, version),
                [format!("• marker-{version}")]
            );
        }
        for missing in ["1.9", "1.9.1", "1.1", "9.0", "2.0.0", "v1.9.0", ""] {
            let error = select(HISTORY, missing).unwrap_err();
            assert!(error.contains("has no section"), "{missing}: {error}");
        }
        assert!(select("", "3.0.0").is_err());
    }

    #[test]
    fn a_prerelease_is_another_version() {
        let file = "## [2.0.0] - 2026-02-02\n\nstable\n\n## [2.0.0-rc.1] - 2026-01-01\n\ncandidate\n\n\
                    ## [2.0.0+build.5]\n\nbuild\n";
        assert_eq!(select_text(file, "2.0.0"), ["stable"]);
        assert_eq!(select_text(file, "2.0.0-rc.1"), ["candidate"]);
        assert!(select(file, "2.0.0-rc").is_err());
        assert_eq!(select_text(file, "2.0.0+build.5"), ["build"]);
    }

    #[test]
    fn a_doubtful_section_is_not_used() {
        for (file, reason) in [
            (
                "## [3.0.0]\n\none\n\n## [3.0.0] - 2026-01-01\n\ntwo\n",
                "more than one",
            ),
            ("## [3.0.0]\n\n## [0.9.0]\n\nold\n", "is empty"),
            ("## [3.0.0]\n\n<!-- only a comment -->\n", "is empty"),
            ("## [3.0.0] - 2026-13-01\n\nnotes\n", "ends with"),
            ("## [3.0.0] - soon\n\nnotes\n", "ends with"),
            ("## [3.0.0] 2026-01-01\n\nnotes\n", "ends with"),
            ("# [3.0.0]\n\nnotes\n", "has no section"),
            ("### [3.0.0]\n\nnotes\n", "has no section"),
        ] {
            let error = select(file, "3.0.0").unwrap_err();
            assert!(error.contains(reason), "{file}: {error}");
        }
    }

    #[test]
    fn a_sole_release_needs_neither_a_date_nor_a_last_line_break() {
        let notes = select("# Changelog\n\n## [3.0.0]\n\n- all of it", "3.0.0").unwrap();
        assert_eq!((notes.date.as_deref(), &*notes.version), (None, "3.0.0"));
        assert_eq!(text(&notes), ["• all of it"]);
    }

    #[test]
    fn headings_in_code_and_quotations_end_nothing() {
        let file = "\
## [0.9.0]

```text
## [3.0.0]
fenced
```

## [3.0.0]

before

```text
## [0.9.0] - 2026-01-01
    kept
```

> ## [0.8.0]
> quoted

- item

  ## [0.7.0]

after

Setext heading
---

other
";
        let expected = [
            "before",
            "## [0.9.0] - 2026-01-01\n    kept",
            "  [0.8.0]",
            "  quoted",
            "• item",
            "  [0.7.0]",
            "after",
        ];
        assert_eq!(select_text(file, "3.0.0"), expected);
        // The same file from Windows.
        let windows = file.replace('\n', "\r\n");
        assert_eq!(select_text(&windows, "3.0.0"), expected);
        let kinds = select(file, "3.0.0").unwrap().blocks;
        assert_eq!((kinds[1].kind, kinds[2].kind), (Kind::Code, Kind::Heading));
    }

    #[test]
    fn lists_keep_their_order_levels_and_paragraphs() {
        let file = "\
## [3.0.0]

1. one
   continued
   - nested
     1. deep

   second paragraph
2. two\\
   new line

- **bold** and *italic* and ***both***
- ![picture](https://private.invalid/p.png) <b>tag</b>
";
        let notes = select(file, "3.0.0").unwrap();
        assert_eq!(
            text(&notes),
            [
                "1. one continued",
                "  • nested",
                "    1. deep",
                "  second paragraph",
                "2. two\nnew line",
                "• bold and italic and both",
                "• picture tag",
            ]
        );
        let styles: Vec<_> = notes.blocks[5]
            .spans
            .iter()
            .map(|span| (&*span.text, span.bold, span.italic))
            .collect();
        assert_eq!(
            styles,
            [
                ("bold", true, false),
                (" and ", false, false),
                ("italic", false, true),
                (" and ", false, false),
                ("both", true, true)
            ]
        );
    }
}
