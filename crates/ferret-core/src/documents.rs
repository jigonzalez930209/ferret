//! HTML for the previewer: readable blocks out of a page (PDF, Office, SVG and other
//! documents are previewed by the official plugins).
use crate::preview::{MdBlock, MdSpan};

/// `&amp;` `&lt;` `&gt;` `&quot;` `&apos;` `&nbsp;` and numeric references.
pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        let Some(semi) = after.find(';').filter(|&i| i <= 10) else {
            out.push('&');
            rest = &after[1..];
            continue;
        };
        let entity = &after[1..semi];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            e if e.starts_with("#x") || e.starts_with("#X") => {
                u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32)
            }
            e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// HTML as readable blocks: headings, paragraphs, list items, code; scripts and
/// styles dropped.
pub fn html_blocks(html: &str) -> Vec<MdBlock> {
    let mut blocks = Vec::new();
    let mut buf = String::new();
    let mut kind: Option<(u8, bool)> = None; // (heading level, list item)
    let mut skip_until: Option<&str> = None;
    let mut pre = false;
    let mut rest = html;
    let flush = |buf: &mut String, kind: Option<(u8, bool)>, pre: bool, blocks: &mut Vec<MdBlock>| {
        let text = if pre {
            buf.trim_matches('\n').to_owned()
        } else {
            buf.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        buf.clear();
        if text.is_empty() {
            return;
        }
        blocks.push(match kind {
            _ if pre => MdBlock::Code(text),
            Some((level, _)) if level > 0 => MdBlock::Heading(level, vec![MdSpan::plain(text)]),
            Some((_, true)) => MdBlock::Item(0, vec![MdSpan::plain(text)]),
            _ => MdBlock::Paragraph(vec![MdSpan::plain(text)]),
        });
    };
    while let Some(lt) = rest.find('<') {
        if skip_until.is_none() {
            buf.push_str(&decode_entities(&rest[..lt]));
        }
        let Some(gt) = rest[lt..].find('>') else { break };
        let tag = rest[lt + 1..lt + gt].to_ascii_lowercase();
        rest = &rest[lt + gt + 1..];
        let closing = tag.starts_with('/');
        let name = tag
            .trim_start_matches('/')
            .split([' ', '/', '\t', '\n'])
            .next()
            .unwrap_or("")
            .to_owned();
        if let Some(end) = skip_until {
            if closing && name == end {
                skip_until = None;
            }
            continue;
        }
        match name.as_str() {
            "script" | "style" | "head" | "noscript" if !closing => {
                skip_until = Some(match name.as_str() {
                    "script" => "script",
                    "style" => "style",
                    "head" => "head",
                    _ => "noscript",
                });
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                flush(&mut buf, kind, pre, &mut blocks);
                kind = (!closing).then(|| (name.as_bytes()[1] - b'0', false));
            }
            "li" => {
                flush(&mut buf, kind, pre, &mut blocks);
                kind = (!closing).then_some((0, true));
            }
            "pre" => {
                flush(&mut buf, kind, pre, &mut blocks);
                pre = !closing;
            }
            "br" => buf.push('\n'),
            "p" | "div" | "tr" | "section" | "article" | "blockquote" | "table" | "ul" | "ol" | "hr" => {
                flush(&mut buf, kind, pre, &mut blocks);
                if name == "hr" {
                    blocks.push(MdBlock::Rule);
                }
            }
            "td" | "th" if closing => buf.push_str("  "),
            _ => {}
        }
    }
    if skip_until.is_none() {
        buf.push_str(&decode_entities(rest));
    }
    flush(&mut buf, kind, pre, &mut blocks);
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities() {
        assert_eq!(
            decode_entities("a &lt;b&gt; &#233; &#x41; &bogus; &"),
            "a <b> é A &bogus; &"
        );
    }

    #[test]
    fn html_to_blocks() {
        let html = "<html><head><title>x</title><style>p{}</style></head><body><h1>Title</h1><p>Some <b>bold</b>\n text.</p><ul><li>one</li><li>two</li></ul><script>alert(1)</script><pre>code\n  here</pre></body></html>";
        let blocks = html_blocks(html);
        assert_eq!(
            blocks,
            vec![
                MdBlock::Heading(1, vec![MdSpan::plain("Title")]),
                MdBlock::Paragraph(vec![MdSpan::plain("Some bold text.")]),
                MdBlock::Item(0, vec![MdSpan::plain("one")]),
                MdBlock::Item(0, vec![MdSpan::plain("two")]),
                MdBlock::Code("code\n  here".into()),
            ]
        );
    }
}
