// SPDX-License-Identifier: GPL-3.0-only
//! Fluxer's message markdown for GTK labels: **bold**, *italics*, __underline__, ~~strike~~,
//! `code`, code blocks, > quotes, # headings, -# small text, lists, ||spoilers||, [masked](links),
//! bare links, mentions of people, roles and channels, @everyone/@here, custom emoji and
//! <t:…> timestamps, turned into Pango markup. Links are only http(s) and FluxCtrl's own
//! (`user:`, `channel:`, `role:`, `spoiler:`), opened by the message view.

use gtk::glib;

use crate::store;

fn esc(s: &str) -> String {
    glib::markup_escape_text(s).to_string()
}

pub struct Ctx<'a> {
    pub guild: Option<&'a str>,
    /// Spoilers shown (tapped).
    pub reveal: bool,
    spoiler_n: usize,
}

impl<'a> Ctx<'a> {
    pub fn new(guild: Option<&'a str>, reveal: bool) -> Self {
        Ctx { guild, reveal, spoiler_n: 0 }
    }
}

/// The whole message as Pango markup.
pub fn to_markup(text: &str, ctx: &mut Ctx) -> String {
    let mut out = String::new();
    let lines: Vec<&str> = text.split('\n').collect();
    let mut i = 0;
    let mut quote_rest = false;
    while i < lines.len() {
        let line = lines[i];
        // A fenced code block.
        if let Some(rest) = line.trim_start().strip_prefix("```") {
            let mut code = vec![];
            let mut first = rest.to_string();
            // ```lang or ```code on one line
            let closed_same = first.len() >= 3 && first.ends_with("```");
            if closed_same {
                first.truncate(first.len() - 3);
                code.push(first);
                i += 1;
            } else {
                if !first.trim().is_empty() && first.contains(' ') {
                    code.push(first);
                }
                i += 1;
                while i < lines.len() {
                    let l = lines[i];
                    if let Some(p) = l.find("```") {
                        let before = &l[..p];
                        if !before.is_empty() {
                            code.push(before.to_string());
                        }
                        i += 1;
                        break;
                    }
                    code.push(l.to_string());
                    i += 1;
                }
            }
            out.push_str(&format!("<span font_family=\"monospace\" size=\"92%\" background=\"#888888\" bgalpha=\"14%\">{}</span>", esc(&code.join("\n"))));
            if i < lines.len() {
                out.push('\n');
            }
            continue;
        }
        let mut l = line;
        let mut quoted = quote_rest;
        if let Some(r) = l.strip_prefix(">>> ") {
            quote_rest = true;
            quoted = true;
            l = r;
        } else if let Some(r) = l.strip_prefix("> ").or(if l == ">" { Some("") } else { None }) {
            quoted = true;
            l = r;
        }
        let mut piece;
        if let Some(r) = l.strip_prefix("### ") {
            piece = format!("<b>{}</b>", inline(r, ctx));
        } else if let Some(r) = l.strip_prefix("## ") {
            piece = format!("<span size=\"large\" weight=\"bold\">{}</span>", inline(r, ctx));
        } else if let Some(r) = l.strip_prefix("# ") {
            piece = format!("<span size=\"x-large\" weight=\"bold\">{}</span>", inline(r, ctx));
        } else if let Some(r) = l.strip_prefix("-# ") {
            piece = format!("<span size=\"small\" alpha=\"70%\">{}</span>", inline(r, ctx));
        } else {
            let trimmed = l.trim_start();
            let indent = l.len() - trimmed.len();
            if let Some(r) = trimmed.strip_prefix("- ").or(trimmed.strip_prefix("* ")) {
                piece = format!("{}• {}", "  ".repeat(indent / 2 + 1), inline(r, ctx));
            } else if let Some((n, r)) = trimmed.split_once(". ").filter(|(n, _)| !n.is_empty() && n.len() < 4 && n.chars().all(|c| c.is_ascii_digit())) {
                piece = format!("{}{n}. {}", "  ".repeat(indent / 2 + 1), inline(r, ctx));
            } else {
                piece = inline(l, ctx);
            }
        }
        if quoted {
            piece = format!("<span foreground=\"#888888\" fgalpha=\"55%\">▎</span> {piece}");
        }
        out.push_str(&piece);
        if i + 1 < lines.len() {
            out.push('\n');
        }
        i += 1;
    }
    out
}

fn find_close(chars: &[char], from: usize, delim: &[char]) -> Option<usize> {
    let n = delim.len();
    let mut j = from;
    while j + n <= chars.len() {
        if chars[j] == '\\' {
            j += 2;
            continue;
        }
        if chars[j..j + n] == *delim && j > from {
            return Some(j);
        }
        j += 1;
    }
    None
}

fn is_url_char(c: char) -> bool {
    !c.is_whitespace() && c != '<' && c != '>' && c != '"'
}

/// Inline formatting of one line.
pub fn inline(s: &str, ctx: &mut Ctx) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let rest = |i: usize| chars[i..].iter().collect::<String>();
    while i < chars.len() {
        let c = chars[i];
        // Escapes
        if c == '\\' && i + 1 < chars.len() && "*_~`|\\<>#[]()-".contains(chars[i + 1]) {
            out.push_str(&esc(&chars[i + 1].to_string()));
            i += 2;
            continue;
        }
        // Inline code
        if c == '`' {
            let ticks = if chars.get(i + 1) == Some(&'`') { 2 } else { 1 };
            let delim: Vec<char> = vec!['`'; ticks];
            if let Some(j) = find_close(&chars, i + ticks, &delim) {
                let code: String = chars[i + ticks..j].iter().collect();
                out.push_str(&format!("<span font_family=\"monospace\" background=\"#888888\" bgalpha=\"20%\">{}</span>", esc(&code)));
                i = j + ticks;
                continue;
            }
        }
        // Styles
        let styles: [(&[char], &str, &str); 7] = [
            (&['*', '*', '*'], "<b><i>", "</i></b>"),
            (&['*', '*'], "<b>", "</b>"),
            (&['_', '_'], "<u>", "</u>"),
            (&['~', '~'], "<s>", "</s>"),
            (&['|', '|'], "", ""),
            (&['*'], "<i>", "</i>"),
            (&['_'], "<i>", "</i>"),
        ];
        let mut done = false;
        for (d, open, close) in styles {
            let n = d.len();
            if i + n <= chars.len() && chars[i..i + n] == *d {
                // A single _ inside a word isn't italics (snake_case).
                if d == ['_'] && i > 0 && chars[i - 1].is_alphanumeric() {
                    break;
                }
                if d == ['*'] && chars.get(i + 1).is_some_and(|c| c.is_whitespace()) {
                    break;
                }
                if let Some(j) = find_close(&chars, i + n, d) {
                    if d == ['_'] && chars.get(j + 1).is_some_and(|c| c.is_alphanumeric()) {
                        continue;
                    }
                    let inner: String = chars[i + n..j].iter().collect();
                    let body = inline(&inner, ctx);
                    if d == ['|', '|'] {
                        ctx.spoiler_n += 1;
                        if ctx.reveal {
                            out.push_str(&format!("<span background=\"#888888\" bgalpha=\"26%\">{body}</span>"));
                        } else {
                            let hidden: String = inner.chars().map(|c| if c.is_whitespace() { ' ' } else { '█' }).take(40).collect();
                            out.push_str(&format!("<a href=\"spoiler:{}\"><span foreground=\"#777\" underline=\"none\">{}</span></a>", ctx.spoiler_n, esc(&hidden)));
                        }
                    } else {
                        out.push_str(open);
                        out.push_str(&body);
                        out.push_str(close);
                    }
                    i = j + n;
                    done = true;
                }
                break;
            }
        }
        if done {
            continue;
        }
        // Masked links [text](https://…)
        if c == '[' {
            if let Some(close) = chars[i..].iter().position(|x| *x == ']').map(|p| p + i) {
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(end) = chars[close..].iter().position(|x| *x == ')').map(|p| p + close) {
                        let text: String = chars[i + 1..close].iter().collect();
                        let url: String = chars[close + 2..end].iter().collect();
                        let url = url.trim().trim_start_matches('<').trim_end_matches('>').to_string();
                        if url.starts_with("https://") || url.starts_with("http://") {
                            out.push_str(&format!("<a href=\"{}\">{}</a>", esc(&url), inline(&text, ctx)));
                            i = end + 1;
                            continue;
                        }
                    }
                }
            }
        }
        // <…> tokens: mentions, channels, roles, emoji, timestamps, autolinks.
        if c == '<' {
            if let Some(end) = chars[i..].iter().position(|x| *x == '>').map(|p| p + i) {
                let tok: String = chars[i + 1..end].iter().collect();
                if let Some(m) = token(&tok, ctx) {
                    out.push_str(&m);
                    i = end + 1;
                    continue;
                }
            }
        }
        // Bare links
        let r = if c == 'h' { rest(i) } else { String::new() };
        if r.starts_with("https://") || r.starts_with("http://") {
            let len = chars[i..].iter().take_while(|c| is_url_char(**c)).count();
            let mut url: String = chars[i..i + len].iter().collect();
            while url.ends_with(['.', ',', ')', '!', '?', ':', ';', '\'']) {
                url.pop();
            }
            let n = url.chars().count();
            out.push_str(&format!("<a href=\"{}\">{}</a>", esc(&url), esc(&url)));
            i += n;
            continue;
        }
        if c == '@' {
            let r = rest(i);
            for word in ["@everyone", "@here"] {
                if r.starts_with(word) {
                    out.push_str(&format!("<span weight=\"bold\" foreground=\"{}\">{word}</span>", accent()));
                    i += word.len();
                    done = true;
                    break;
                }
            }
            if done {
                continue;
            }
        }
        out.push_str(&esc(&c.to_string()));
        i += 1;
    }
    out
}

fn accent() -> String {
    let p = crate::theme::palette();
    let a = p.accent;
    format!("#{:02X}{:02X}{:02X}", (a.0 * 255.0) as u8, (a.1 * 255.0) as u8, (a.2 * 255.0) as u8)
}

fn mention_span(text: &str, href: &str) -> String {
    format!("<a href=\"{href}\"><span weight=\"bold\" underline=\"none\" foreground=\"{}\">{}</span></a>", accent(), esc(text))
}

fn token(tok: &str, ctx: &mut Ctx) -> Option<String> {
    if let Some(id) = tok.strip_prefix("@!").or(tok.strip_prefix('@')).filter(|x| !x.starts_with('&') && x.chars().all(|c| c.is_ascii_digit())) {
        let name = store::with(|s| s.name(id, ctx.guild));
        return Some(mention_span(&format!("@{name}"), &format!("user:{id}")));
    }
    if let Some(id) = tok.strip_prefix("@&").filter(|x| x.chars().all(|c| c.is_ascii_digit())) {
        let name = store::with(|s| ctx.guild.and_then(|g| s.guilds.get(g)).and_then(|g| g.roles.iter().find(|r| r.id == id)).map(|r| r.name.clone())).unwrap_or_else(|| crate::i18n::t("role").to_string());
        return Some(mention_span(&format!("@{name}"), &format!("role:{id}")));
    }
    if let Some(id) = tok.strip_prefix('#').filter(|x| x.chars().all(|c| c.is_ascii_digit())) {
        let name = store::with(|s| s.channel(id).map(|c| s.channel_title(c))).unwrap_or_else(|| crate::i18n::t("unknown channel").to_string());
        return Some(mention_span(&format!("#{name}"), &format!("channel:{id}")));
    }
    // <:name:id> and <a:name:id>
    let em = tok.strip_prefix("a:").or(tok.strip_prefix(':'));
    if let Some(e) = em {
        if let Some((name, id)) = e.split_once(':') {
            if id.chars().all(|c| c.is_ascii_digit()) && !id.is_empty() {
                return Some(format!("<span foreground=\"{}\">:{}:</span>", accent(), esc(name)));
            }
        }
    }
    if let Some(t) = tok.strip_prefix("t:") {
        let (ts, style) = t.split_once(':').unwrap_or((t, "f"));
        let ts: i64 = ts.parse().ok()?;
        return Some(format!("<span background=\"#888888\" bgalpha=\"20%\">{}</span>", esc(&crate::ui::util::timestamp_style(ts, style))));
    }
    if tok.starts_with("https://") || tok.starts_with("http://") {
        return Some(format!("<a href=\"{}\">{}</a>", esc(tok), esc(tok)));
    }
    None
}

/// The message as plain text: names for mentions, no formatting (notifications, replies, lists).
pub fn plain(text: &str, guild: Option<&str>) -> String {
    let mut ctx = Ctx::new(guild, false);
    let markup = strip_links(&to_markup(text, &mut ctx));
    let out = match gtk::pango::parse_markup(&markup, '\0') {
        Ok((_, t, _)) => t.to_string(),
        Err(_) => text.to_string(),
    };
    out.replace('█', "▒")
}

/// Pango itself has no <a>: only GtkLabel understands links.
fn strip_links(m: &str) -> String {
    let mut out = String::with_capacity(m.len());
    let mut rest = m;
    while let Some(i) = rest.find("<a href=\"") {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        match after.find('>') {
            Some(j) => rest = &after[j + 1..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.replace("</a>", "")
}

/// Custom emoji in a message (id, name), and whether the message is nothing but emoji (shown big).
pub fn custom_emoji(text: &str) -> (Vec<(String, String)>, bool) {
    let mut found = vec![];
    let mut rest = text;
    let mut leftover = String::new();
    while let Some(start) = rest.find('<') {
        leftover.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('>') else {
            leftover.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let tok = &after[..end];
        let em = tok.strip_prefix("a:").or(tok.strip_prefix(':'));
        match em.and_then(|e| e.split_once(':')).filter(|(_, id)| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit())) {
            Some((name, id)) => found.push((id.to_string(), name.to_string())),
            None => {
                leftover.push('<');
                leftover.push_str(tok);
                leftover.push('>');
            }
        }
        rest = &after[end + 1..];
    }
    leftover.push_str(rest);
    let only = !found.is_empty() && found.len() <= 27 && leftover.trim().is_empty();
    (found, only)
}

/// Only emoji (Unicode), at most a few: shown big like other chat apps.
pub fn is_only_emoji(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > 24 {
        return false;
    }
    t.chars().all(|c| {
        let u = c as u32;
        c.is_whitespace() || (0x1F000..=0x1FAFF).contains(&u) || (0x2600..=0x27BF).contains(&u) || (0x2190..=0x21FF).contains(&u) || (0x2B00..=0x2BFF).contains(&u) || u == 0x200D || u == 0xFE0F || (0xE0020..=0xE007F).contains(&u) || (0x1F1E6..=0x1F1FF).contains(&u) || u == 0x20E3 || u == 0x00A9 || u == 0x00AE || u == 0x3030 || u == 0x303D
    }) && t.chars().any(|c| (c as u32) > 0x2000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn md(s: &str) -> String {
        let mut c = Ctx::new(None, false);
        to_markup(s, &mut c)
    }

    #[test]
    fn styles() {
        assert_eq!(md("**bold** and *it*"), "<b>bold</b> and <i>it</i>");
        assert_eq!(md("snake_case_name"), "snake_case_name");
        assert_eq!(md("__u__ ~~s~~"), "<u>u</u> <s>s</s>");
        assert_eq!(md("`a<b`"), "<span font_family=\"monospace\" background=\"#888888\" bgalpha=\"20%\">a&lt;b</span>");
        assert!(md("see https://example.org/x.").contains("<a href=\"https://example.org/x\">"));
        assert!(md("[site](https://example.org)").contains("<a href=\"https://example.org\">site</a>"));
        assert!(md("||secret||").contains("spoiler:1"));
        assert!(md("```\nlet x = 1;\n```").contains("let x = 1;"));
        assert!(md("> quoted").contains("▎"));
        let m = md("**a *b* c** <t:0:R> ||x|| [y](https://z)");
        assert!(gtk::pango::parse_markup(&strip_links(&m), '\0').is_ok(), "{m}");
        assert_eq!(plain("**hi** [x](https://e.org)", None), "hi x");
    }

    #[test]
    fn emoji() {
        assert!(is_only_emoji("😀👍"));
        assert!(!is_only_emoji("hi 😀"));
        let (e, only) = custom_emoji("<:blob:123><a:wave:456>");
        assert_eq!(e.len(), 2);
        assert!(only);
    }
}
