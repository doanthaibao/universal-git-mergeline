//! Turns the Markdown of a description or comment into HTML that is safe to
//! put in the page.
//!
//! The text comes from a forge and may be written by anyone, so nothing in it
//! is trusted: raw HTML is shown as text, links keep only web and mail
//! addresses, and images are not loaded (they would tell their server who is
//! reading); each becomes a link to the image instead.

use pulldown_cmark::{CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, html};

/// Whether a link may be followed: web and mail addresses only.
fn safe(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
}

/// Renders `markdown` as HTML.
pub fn to_html(markdown: &str) -> String {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);

    // One entry per open link or image: whether its closing tag is written.
    let mut open: Vec<bool> = Vec::new();
    let mut events: Vec<Event> = Vec::new();
    for event in Parser::new_ext(markdown, options) {
        match event {
            // Raw HTML is shown as the text that was typed.
            Event::Html(text) | Event::InlineHtml(text) => events.push(Event::Text(text)),
            Event::Start(Tag::Link {
                dest_url,
                title,
                id,
                link_type,
            }) => {
                let keep = safe(&dest_url);
                open.push(keep);
                if keep {
                    events.push(Event::Start(Tag::Link {
                        dest_url,
                        title,
                        id,
                        link_type,
                    }));
                }
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                let keep = safe(&dest_url);
                open.push(keep);
                if keep {
                    events.push(Event::Start(Tag::Link {
                        link_type: LinkType::Inline,
                        dest_url,
                        title: CowStr::Borrowed("An image; opens in your browser"),
                        id: CowStr::Borrowed(""),
                    }));
                }
                events.push(Event::Text(CowStr::Borrowed("Image: ")));
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if open.pop() == Some(true) {
                    events.push(Event::End(TagEnd::Link));
                }
            }
            other => events.push(other),
        }
    }
    let mut out = String::with_capacity(markdown.len() * 3 / 2);
    html::push_html(&mut out, events.into_iter());
    out
}

#[cfg(test)]
mod tests {
    use super::to_html;

    #[test]
    fn ordinary_markdown_renders() {
        let html = to_html(
            "# Title\n\nSome **bold** and `code`.\n\n- one\n- [x] done\n\n```rust\nlet a = 1;\n```\n",
        );
        assert!(html.contains("<h1>Title</h1>"));
        assert!(html.contains("<strong>bold</strong>") && html.contains("<code>code</code>"));
        assert!(html.contains("<li>one</li>"));
        assert!(html.contains(r#"type="checkbox""#) && html.contains("checked"));
        assert!(html.contains(r#"<pre><code class="language-rust">let a = 1;"#));
        let table = to_html("| a | b |\n|---|---|\n| 1 | 2 |\n");
        assert!(table.contains("<table>") && table.contains("<td>2</td>"));
        assert!(to_html("~~gone~~").contains("<del>gone</del>"));
    }

    #[test]
    fn raw_html_is_shown_as_text_and_never_run() {
        let html = to_html(
            "Hi <script>alert(1)</script> and <img src=x onerror=alert(2)>\n\n<iframe src=\"https://x\"></iframe>\n",
        );
        assert!(!html.contains("<script") && !html.contains("<img") && !html.contains("<iframe"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(html.contains("&lt;iframe"));
    }

    #[test]
    fn links_keep_only_web_and_mail_addresses() {
        let html = to_html(
            "[ok](https://example.com/a?b=1&c=2) [mail](mailto:a@b.c) [bad](javascript:alert(1)) [file](file:///etc/passwd) [odd]( JaVaScRiPt:x)",
        );
        assert!(html.contains(r#"<a href="https://example.com/a?b=1&amp;c=2">ok</a>"#));
        assert!(html.contains(r#"<a href="mailto:a@b.c">mail</a>"#));
        let lower = html.to_lowercase();
        assert!(!lower.contains("href=\"javascript") && !lower.contains("href=\" javascript"));
        assert_eq!(html.matches("<a ").count(), 2, "{html}");
        assert!(
            html.contains("bad") && html.contains("file"),
            "the words stay, without a link"
        );
    }

    #[test]
    fn a_quote_in_a_link_cannot_break_out_of_its_attribute() {
        let html = to_html(r#"[x](https://example.com/"onmouseover="alert(1))"#);
        assert!(!html.contains(r#""onmouseover=""#), "{html}");
    }

    #[test]
    fn images_are_not_loaded_but_linked() {
        let html =
            to_html("![a chart](https://example.com/c.png) ![x](data:image/png;base64,AAAA)");
        assert!(!html.contains("<img"));
        assert!(html.contains(r#"<a href="https://example.com/c.png""#));
        assert!(html.contains("Image: a chart</a>"));
        assert!(
            html.contains("Image: x") && !html.contains("data:image"),
            "{html}"
        );
    }
}
