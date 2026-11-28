//! CAML → paragraphs.
//!
//! California wraps section text in its own small XML vocabulary
//! (`caml:Content`), and the shape is the one this project already knows how
//! to read: a flat run of `<p>` elements whose hierarchy lives only in the
//! designator that opens each one.
//!
//! ```text
//! <p>(a)<span class="EnSpace"/>Each meeting to develop … shall be conducted by …</p>
//! <p>(b)<span class="EnSpace"/>The individualized education program team shall include …</p>
//! <p>(1)<span class="EnSpace"/>One or both of the pupil's parents …</p>
//! ```
//!
//! So [`super::paragraph`] does the work unchanged. Two differences from the
//! federal XML are worth naming: the designator is separated from its text by
//! an `EnSpace` element rather than a space, and the payload is UTF-8 where
//! the surrounding `.dat` dump is byte-oriented — decoding it as Latin-1
//! turns every apostrophe into `â€™`.

use anyhow::{Context, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};

use super::paragraph::{parse_lead, strip_markers, Stack, Step, ITALIC_CLOSE, ITALIC_OPEN};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paragraph {
    /// Designator path, e.g. `["b", "1"]`.
    pub path: Vec<String>,
    /// `Cal. Educ. Code § 56341(b)(1)`.
    pub citation: String,
    /// This paragraph carried no designator of its own and continues the one
    /// above it. Ed Code § 56341(b)(2) is written as two paragraphs; both are
    /// (b)(2), and a reader shown two `(2)` headings would reasonably think
    /// the statute numbered something twice.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub continuation: bool,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Content {
    pub paragraphs: Vec<Paragraph>,
    /// Designator sequences the reader could not place, reported per section
    /// rather than dropped — losing one loses statutory text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub irregularities: Vec<String>,
}

/// Parses one section's CAML payload into addressable paragraphs.
pub fn parse(xml: &[u8], citation: &str) -> Result<Content> {
    // The dump hands these over as raw bytes; they are UTF-8.
    let text = std::str::from_utf8(xml).map_or_else(
        |_| String::from_utf8_lossy(xml).into_owned(),
        ToString::to_string,
    );

    let mut reader = Reader::from_str(&text);
    let config = reader.config_mut();
    config.trim_text(false);
    config.check_end_names = false;

    let mut content = Content::default();
    let mut stack = Stack::new();
    let mut buffer = String::new();
    let mut in_paragraph = false;
    let mut lead_in = false;
    // A LOB is fetched by byte range. The failure mode that matters is a range
    // that stops short: the XML then parses cleanly right up to where it was
    // cut, and yields a section quietly missing its tail. So a root element
    // that opens must be seen to close.
    let mut root_open = false;
    let mut root_closed = false;

    loop {
        match reader
            .read_event()
            .context("section text is not well-formed CAML")?
        {
            Event::Start(event) => match local_name(event.name().as_ref()) {
                b"Content" => root_open = true,
                b"p" => {
                    in_paragraph = true;
                    buffer.clear();
                }
                b"i" | b"em" if in_paragraph => buffer.push(ITALIC_OPEN),
                _ => {}
            },
            Event::End(event) => match local_name(event.name().as_ref()) {
                b"Content" => root_closed = true,
                b"p" if in_paragraph => {
                    in_paragraph = false;
                    let raw = collapse(&buffer);
                    if !raw.is_empty() {
                        lead_in = push(&mut content, &mut stack, citation, &raw, lead_in);
                    }
                }
                b"i" | b"em" if in_paragraph => buffer.push(ITALIC_CLOSE),
                _ => {}
            },
            // `<span class="EnSpace"/>` separates a designator from its text.
            // Without a space in its place the two run together and the
            // designator stops being recognisable.
            Event::Empty(_) if in_paragraph => buffer.push(' '),
            Event::Text(text) if in_paragraph => {
                buffer.push_str(&text.unescape().unwrap_or_default());
            }
            Event::CData(data) if in_paragraph => {
                buffer.push_str(&String::from_utf8_lossy(&data));
            }
            Event::Eof => break,
            _ => {}
        }
    }
    anyhow::ensure!(
        !root_open || root_closed,
        "section text ends without closing its root element \u{2014} the fetched \
         range is truncated, and the section would be silently short"
    );
    Ok(content)
}

/// Returns whether this paragraph introduces a list, for the next one.
fn push(
    content: &mut Content,
    stack: &mut Stack,
    citation: &str,
    raw: &str,
    descend: bool,
) -> bool {
    let (lead, body) = parse_lead(raw);
    let mut first = descend;
    for token in &lead.designators {
        let step = if first {
            stack.push_after_lead_in(token)
        } else {
            stack.push(token)
        };
        first = false;
        if let Step::Irregular { reason, .. } = step {
            content.irregularities.push(format!("{citation}: {reason}"));
        }
    }
    let path = stack.path();
    let text = strip_markers(if lead.designators.is_empty() {
        raw
    } else {
        body
    });
    content.paragraphs.push(Paragraph {
        citation: if path.is_empty() {
            citation.to_string()
        } else {
            format!("{citation}({})", path.join(")("))
        },
        continuation: lead.designators.is_empty() && !path.is_empty(),
        path,
        text: text.clone(),
    });
    super::paragraph::is_lead_in(&text)
}

/// `caml:Content` → `Content`; the namespace prefix is not significant here.
fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().position(|b| *b == b':') {
        Some(at) => &name[at + 1..],
        None => name,
    }
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const CITE: &str = "Cal. Educ. Code \u{a7} 56341";

    /// The opening of § 56341 as California actually publishes it.
    const REAL: &[u8] = r#"<caml:Content xmlns:caml="http://lc.ca.gov/legalservices/schemas/caml.1#">
<p>(a)<span class="EnSpace"/>Each meeting to develop, review, or revise the individualized education program of an individual with exceptional needs shall be conducted by an individualized education program team.</p>
<p>(b)<span class="EnSpace"/>The individualized education program team shall include all of the following:</p>
<p>(1)<span class="EnSpace"/>One or both of the pupil’s parents, a representative selected by a parent, or both, in accordance with the federal Individuals with Disabilities Education Act (20 U.S.C. Sec. 1400 et seq.).</p>
<p>(2)<span class="EnSpace"/>Not less than one regular education teacher of the pupil.</p>
</caml:Content>"#.as_bytes();

    #[test]
    fn paragraphs_are_addressed_the_way_the_statute_is_cited() {
        let content = parse(REAL, CITE).unwrap();
        let cites: Vec<&str> = content
            .paragraphs
            .iter()
            .map(|p| p.citation.as_str())
            .collect();
        assert_eq!(
            cites,
            vec![
                "Cal. Educ. Code \u{a7} 56341(a)",
                "Cal. Educ. Code \u{a7} 56341(b)",
                "Cal. Educ. Code \u{a7} 56341(b)(1)",
                "Cal. Educ. Code \u{a7} 56341(b)(2)",
            ]
        );
        assert!(
            content.irregularities.is_empty(),
            "expected empty, got {:?}",
            content.irregularities
        );
    }

    #[test]
    fn the_enspace_element_becomes_a_space_so_the_designator_detaches() {
        let content = parse(REAL, CITE).unwrap();
        assert!(
            content.paragraphs[0]
                .text
                .starts_with("Each meeting to develop"),
            "got: {:?}",
            content.paragraphs[0].text
        );
    }

    #[test]
    fn the_lead_in_colon_puts_the_numbered_items_underneath_it() {
        // `(b) … shall include all of the following:` then `(1)` — without the
        // lead-in rule `(1)` could not open a level under `(b)`.
        let content = parse(REAL, CITE).unwrap();
        assert_eq!(content.paragraphs[2].path, vec!["b", "1"]);
    }

    #[test]
    fn a_continuation_shares_its_parents_citation_and_says_so() {
        // Ed Code § 56341(b)(2) is published as two paragraphs, the second
        // undesignated. Both are (b)(2); only the first is numbered.
        let xml = "<caml:Content>\
            <p>(a)<span class=\"EnSpace\"/>Each meeting shall be conducted by a team.</p>\
            <p>(b)<span class=\"EnSpace\"/>The team shall include all of the following:</p>\
            <p>(1)<span class=\"EnSpace\"/>One or both of the parents.</p>\
            <p>(2)<span class=\"EnSpace\"/>Not less than one regular education teacher.</p>\
            <p>The regular education teacher shall participate in the review.</p>\
            </caml:Content>"
            .as_bytes();
        let content = parse(xml, CITE).unwrap();
        assert_eq!(content.paragraphs.len(), 5);
        let last = &content.paragraphs[4];
        assert_eq!(last.citation, "Cal. Educ. Code \u{a7} 56341(b)(2)");
        assert_eq!(last.path, vec!["b", "2"]);
        assert!(last.continuation);
        assert!(!content.paragraphs[3].continuation);
    }

    #[test]
    fn a_run_of_designators_addresses_the_deepest_one() {
        // § 56341(d)(1) is published as a single paragraph opening `(d)(1)`.
        // Reading only the last token would file it under whatever preceded.
        let xml = "<caml:Content>\
            <p>(a)<span class=\"EnSpace\"/>Each meeting shall be conducted by a team.</p>\
            <p>(b)<span class=\"EnSpace\"/>The team shall include a parent.</p>\
            <p>(c)<span class=\"EnSpace\"/>In accordance with federal regulations.</p>\
            <p>(d)<span class=\"EnSpace\"/>(1)<span class=\"EnSpace\"/>The agency shall invite.</p>\
            </caml:Content>"
            .as_bytes();
        let content = parse(xml, CITE).unwrap();
        assert_eq!(content.paragraphs[3].path, vec!["d", "1"]);
        assert_eq!(
            content.paragraphs[3].citation,
            "Cal. Educ. Code \u{a7} 56341(d)(1)"
        );
        assert!(
            content.irregularities.is_empty(),
            "expected empty, got {:?}",
            content.irregularities
        );
    }

    #[test]
    fn utf8_survives_the_round_trip() {
        let content = parse(REAL, CITE).unwrap();
        assert!(
            content.paragraphs[2].text.contains('\u{2019}'),
            "the apostrophe must stay an apostrophe, not become mojibake"
        );
        assert!(!content.paragraphs[2].text.contains('\u{fffd}'));
    }

    #[test]
    fn the_namespace_prefix_is_not_load_bearing() {
        let plain = b"<Content><p>(a) Text.</p></Content>";
        assert_eq!(parse(plain, CITE).unwrap().paragraphs.len(), 1);
    }

    #[test]
    fn undesignated_text_keeps_the_bare_section_citation() {
        let xml = b"<caml:Content><p>This section shall become inoperative.</p></caml:Content>";
        let content = parse(xml, CITE).unwrap();
        assert_eq!(content.paragraphs[0].citation, CITE);
        assert!(
            content.paragraphs[0].path.is_empty(),
            "expected empty, got {:?}",
            content.paragraphs[0].path
        );
    }

    #[test]
    fn an_unplaceable_designator_is_reported_not_dropped() {
        let xml = b"<caml:Content><p>(a) First.</p><p>(c) Third.</p></caml:Content>";
        let content = parse(xml, CITE).unwrap();
        assert_eq!(content.paragraphs.len(), 2, "the text is kept regardless");
        assert_eq!(content.irregularities.len(), 1);
        assert!(content.irregularities[0].contains("56341"));
    }

    #[test]
    fn a_truncated_range_is_caught_rather_than_yielding_a_short_section() {
        // Cutting the payload mid-document is what a wrong byte range
        // produces, and it parses cleanly right up to the cut.
        let cut = &REAL[..REAL.len() / 2];
        let error = parse(cut, CITE).unwrap_err().to_string();
        assert!(error.contains("truncated"), "got: {error}");
    }

    #[test]
    fn a_complete_document_without_a_root_wrapper_is_still_accepted() {
        assert_eq!(
            parse(b"<p>(a) Text.</p>", CITE).unwrap().paragraphs.len(),
            1
        );
    }
}
