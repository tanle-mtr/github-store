use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use gs_forge::github::resolve_readme_url;

use crate::images::PixelImage;

#[derive(Clone)]
pub struct RawMdBlock {
    pub kind: i32,
    pub text: String,
    pub img_px: Option<PixelImage>,
    pub img_h: i32,
}

impl RawMdBlock {
    /// Convert to Slint model — MUST be called on the UI thread (constructs `slint::Image`).
    pub fn to_slint(&self) -> crate::MdBlockData {
        crate::MdBlockData {
            kind: self.kind,
            text: self.text.clone().into(),
            img: self
                .img_px
                .as_ref()
                .map(|p| p.to_slint())
                .unwrap_or_default(),
            has_img: self.img_px.is_some(),
            img_h: self.img_h,
        }
    }
}

pub fn to_slint_md(blocks: &[RawMdBlock]) -> Vec<crate::MdBlockData> {
    blocks.iter().map(|b| b.to_slint()).collect()
}

/// Converts Markdown into displayable structured blocks for Slint, and returns a list of
/// `(block_index, absolute_image_url)` to fetch asynchronously.
pub fn render_markdown_blocks(
    markdown: &str,
    owner: &str,
    repo: &str,
    branch: &str,
    host: &str,
    mirror_template: Option<&str>,
) -> (Vec<RawMdBlock>, Vec<(usize, String)>) {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(markdown, opts);

    struct TempBlock {
        kind: i32,
        text: String,
        image_src: Option<String>,
    }

    let mut temp: Vec<TempBlock> = Vec::new();
    let mut buf = String::new();
    let mut cur_kind: i32 = 3;
    let mut in_code = false;
    let mut code_buf = String::new();
    let mut pending_imgs: Vec<String> = Vec::new();
    let mut in_heading = false;

    let flush_para =
        |temp: &mut Vec<TempBlock>, buf: &mut String, kind: i32, pending_imgs: &mut Vec<String>| {
            let text = buf.trim().to_string();
            if !text.is_empty() {
                temp.push(TempBlock {
                    kind,
                    text,
                    image_src: None,
                });
            }
            buf.clear();
            for src in pending_imgs.drain(..) {
                temp.push(TempBlock {
                    kind: 8,
                    text: String::new(),
                    image_src: Some(src),
                });
            }
        };

    for event in parser {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                flush_para(&mut temp, &mut buf, cur_kind, &mut pending_imgs);
                cur_kind = match level {
                    HeadingLevel::H1 => 0,
                    HeadingLevel::H2 => 1,
                    _ => 2,
                };
                in_heading = true;
            }
            Event::End(TagEnd::Heading(_)) => {
                flush_para(&mut temp, &mut buf, cur_kind, &mut pending_imgs);
                cur_kind = 3;
                in_heading = false;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                flush_para(&mut temp, &mut buf, 3, &mut pending_imgs);
                in_code = true;
                code_buf.clear();
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.to_string(),
                    _ => String::new(),
                };
                if !lang.is_empty() {
                    // remember language for minor context; skip prefix noise
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code = false;
                let c = code_buf.trim_end_matches('\n').to_string();
                if !c.trim().is_empty() {
                    temp.push(TempBlock {
                        kind: 4,
                        text: c.chars().take(6000).collect(),
                        image_src: None,
                    });
                }
                code_buf.clear();
            }
            Event::Start(Tag::BlockQuote(_)) => {
                flush_para(&mut temp, &mut buf, 3, &mut pending_imgs);
                cur_kind = 5;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                flush_para(&mut temp, &mut buf, 5, &mut pending_imgs);
                cur_kind = 3;
            }
            Event::Start(Tag::Item) => {
                flush_para(&mut temp, &mut buf, 3, &mut pending_imgs);
                cur_kind = 6;
            }
            Event::End(TagEnd::Item) => {
                flush_para(&mut temp, &mut buf, 6, &mut pending_imgs);
                cur_kind = 3;
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                pending_imgs.push(dest_url.to_string());
            }
            Event::End(TagEnd::Image) => {}
            Event::Rule => {
                flush_para(&mut temp, &mut buf, cur_kind, &mut pending_imgs);
                temp.push(TempBlock {
                    kind: 7,
                    text: String::new(),
                    image_src: None,
                });
            }
            Event::Text(t) => {
                if in_code {
                    code_buf.push_str(&t);
                } else {
                    if !buf.is_empty() && !buf.ends_with(' ') && !buf.ends_with('\n') {
                        let first = t.chars().next().unwrap_or(' ');
                        if !first.is_ascii_punctuation() {
                            // Add space only for latin words
                            if buf
                                .chars()
                                .last()
                                .map(|c| c.is_ascii_alphanumeric())
                                .unwrap_or(false)
                            {
                                buf.push(' ');
                            }
                        }
                    }
                    buf.push_str(&t);
                }
            }
            Event::Code(c) => {
                buf.push('`');
                buf.push_str(&c);
                buf.push('`');
            }
            Event::SoftBreak => {
                if in_code {
                    code_buf.push('\n');
                } else {
                    buf.push('\n');
                }
            }
            Event::HardBreak => {
                if in_code {
                    code_buf.push('\n');
                } else {
                    buf.push('\n');
                }
            }
            Event::Html(h) | Event::InlineHtml(h) => {
                let raw = h.to_string();
                if !in_code && raw.to_lowercase().contains("<img") {
                    flush_para(&mut temp, &mut buf, cur_kind, &mut pending_imgs);
                    for cap in extract_img_srcs(&raw) {
                        temp.push(TempBlock {
                            kind: 8,
                            text: String::new(),
                            image_src: Some(cap),
                        });
                    }
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if !in_heading {
                    flush_para(&mut temp, &mut buf, cur_kind, &mut pending_imgs);
                    cur_kind = 3;
                }
            }
            _ => {}
        }
    }
    flush_para(&mut temp, &mut buf, cur_kind, &mut pending_imgs);

    // Collapse >4 consecutive blank/whitespace blocks and cap very long READMEs reasonably (250 blocks)
    temp.retain(|b| b.kind == 8 || b.kind == 7 || !b.text.trim().is_empty());
    temp.truncate(260);

    let mut blocks = Vec::with_capacity(temp.len());
    let mut images = Vec::new();
    for (idx, tb) in temp.into_iter().enumerate() {
        if let Some(src) = &tb.image_src {
            let r = resolve_readme_url(src, owner, repo, branch, host);
            if !r.is_empty() {
                let resolved = rewrite_raw_via_mirror(&r, mirror_template);
                images.push((idx, resolved));
            }
        }
        blocks.push(RawMdBlock {
            kind: tb.kind,
            text: tb.text,
            img_px: None,
            img_h: 160,
        });
    }

    (blocks, images)
}

fn rewrite_raw_via_mirror(url: &str, mirror_template: Option<&str>) -> String {
    if let Some(tpl) = mirror_template {
        if let Some(r) = gs_domain::utils::mirror_rewriter::apply_template(tpl, url) {
            return r;
        }
    }
    url.to_string()
}

fn extract_img_srcs(html: &str) -> Vec<String> {
    let re = regex::Regex::new(r#"(?i)src\s*=\s*["']([^"']+)["']"#).unwrap();
    re.captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .filter(|s| !s.starts_with("data:"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_readme_blocks() {
        let md = "# Title\n\nHello **world**!\n\n```rust\nfn main() {}\n```\n\n- item one\n- item two\n\n![logo](assets/logo.png)\n\n<img src=\"https://github.com/o/r/blob/main/pic.png\" />\n";
        let (blocks, imgs) = render_markdown_blocks(md, "o", "r", "main", "github.com", None);
        assert!(blocks.iter().any(|b| b.kind == 0));
        assert!(blocks.iter().any(|b| b.kind == 4));
        assert!(blocks.iter().any(|b| b.kind == 6));
        assert_eq!(imgs.len(), 2);
        assert_eq!(
            imgs[0].1,
            "https://raw.githubusercontent.com/o/r/main/assets/logo.png"
        );
        assert_eq!(
            imgs[1].1,
            "https://raw.githubusercontent.com/o/r/main/pic.png"
        );
    }
}
