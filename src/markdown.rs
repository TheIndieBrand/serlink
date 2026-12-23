use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use pulldown_cmark::{Event, Options, Parser, html};
use regex::Regex;
use std::sync::OnceLock;

/// Characters that must be escaped in a URL path we generate.
const PATH_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'<')
    .add(b'>')
    .add(b'`')
    .add(b'#')
    .add(b'?')
    .add(b'%')
    .add(b'{')
    .add(b'}')
    .add(b'|')
    .add(b'\\')
    .add(b'^')
    .add(b'[')
    .add(b']');

/// How links that leave the note are written.
#[derive(Default, Clone)]
pub struct RenderOptions {
    /// Appended to attachment URLs, e.g. `?brain=b123`.
    pub files_query: String,
    /// Read through a share: links to notes outside it become plain text.
    pub shared: bool,
}

pub fn render(content: &str, note_path: &str, resolve: impl Fn(&str) -> Option<String>) -> String {
    render_with(content, note_path, resolve, &RenderOptions::default())
}

pub fn render_with(
    content: &str,
    note_path: &str,
    resolve: impl Fn(&str) -> Option<String>,
    options: &RenderOptions,
) -> String {
    let rendered = render_raw(content, note_path, resolve, options);
    sanitize(&rendered)
}

/// Notes can now come from other people: keep formatting, drop anything active.
fn sanitize(html: &str) -> String {
    static CLEANER: OnceLock<ammonia::Builder<'static>> = OnceLock::new();
    CLEANER
        .get_or_init(|| {
            let mut builder = ammonia::Builder::default();
            builder
                .add_tags([
                    "input",
                    "details",
                    "summary",
                    "mark",
                    "kbd",
                    "sup",
                    "sub",
                    "figure",
                    "figcaption",
                    "audio",
                    "video",
                    "source",
                ])
                .add_generic_attributes(["class", "id", "title"])
                .add_tag_attributes("a", ["data-wikilink"])
                .add_tag_attributes("input", ["type", "checked", "disabled"])
                .add_tag_attributes("audio", ["src", "controls"])
                .add_tag_attributes("video", ["src", "controls", "poster", "width", "height"])
                .add_tag_attributes("source", ["src", "type"])
                .add_tag_attributes("td", ["align", "style"])
                .add_tag_attributes("th", ["align", "style"])
                .add_tag_attribute_values("input", "type", ["checkbox"])
                .url_relative(ammonia::UrlRelative::PassThrough)
                .link_rel(Some("noopener noreferrer"))
                .attribute_filter(|element, attribute, value| match (element, attribute) {
                    ("td" | "th", "style") => {
                        value.starts_with("text-align:").then(|| value.into())
                    }
                    _ => Some(value.into()),
                });
            builder
        })
        .clean(html)
        .to_string()
}

fn render_raw(
    content: &str,
    note_path: &str,
    resolve: impl Fn(&str) -> Option<String>,
    render_options: &RenderOptions,
) -> String {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_SMART_PUNCTUATION);

    let content = strip_frontmatter(content);
    let prepared = preprocess_wikilinks(content, &resolve, render_options.shared);
    let parser = Parser::new_ext(&prepared, options).map(Event::into_static);
    let mut out = String::with_capacity(prepared.len() + 256);
    html::push_html(&mut out, parser);
    rewrite_urls(&out, note_path, render_options)
}

/// Remove a leading YAML frontmatter block from rendered output.
pub fn strip_frontmatter(text: &str) -> &str {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut offset = 0usize;
    let mut started = false;
    for line in text.split_inclusive('\n') {
        offset += line.len();
        let trimmed = line.trim_end_matches(['\r', '\n']).trim();
        if !started {
            if trimmed != "---" {
                return text;
            }
            started = true;
            continue;
        }
        if trimmed == "---" {
            return &text[offset..];
        }
    }
    text
}

/// Replace `[[wikilinks]]` with raw anchors before parsing. Fenced and inline code are kept intact.
fn preprocess_wikilinks(
    content: &str,
    resolve: &impl Fn(&str) -> Option<String>,
    shared: bool,
) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    // First alternative protects inline code spans; the second captures a wikilink.
    let re = RE.get_or_init(|| {
        Regex::new(r"`[^`\n]*`|\[\[([^\[\]\n]{1,300})\]\]").expect("wikilink regex")
    });
    let mut out = String::with_capacity(content.len() + 128);
    let mut in_fence = false;
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            out.push_str(line);
            continue;
        }
        if in_fence {
            out.push_str(line);
            continue;
        }
        let replaced = re.replace_all(line, |caps: &regex::Captures| {
            let Some(raw) = caps.get(1) else {
                return caps[0].to_string();
            };
            wikilink_html(raw.as_str().trim(), resolve, shared)
        });
        out.push_str(&replaced);
    }
    out
}

fn wikilink_html(raw: &str, resolve: &impl Fn(&str) -> Option<String>, shared: bool) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let (target, label) = match raw.split_once('|') {
        Some((t, l)) => (t.trim().to_string(), l.trim().to_string()),
        None => (
            raw.to_string(),
            raw.replace('#', " > ").trim_end_matches(".md").to_string(),
        ),
    };
    let resolved = resolve(&target);
    if resolved.is_none() && shared {
        return format!(
            "<span class=\"wikilink outside\">{}</span>",
            escape_html(&label)
        );
    }
    let (href, class) = match &resolved {
        Some(path) => (format!("#/note/{}", encode_path(path)), "wikilink"),
        None => {
            let clean = target.split('#').next().unwrap_or(&target).trim();
            (format!("#/new/{}", encode_path(clean)), "wikilink missing")
        }
    };
    format!(
        "<a class=\"{class}\" href=\"{href}\" data-wikilink=\"{}\">{}</a>",
        escape_attr(&target),
        escape_html(&label)
    )
}

fn encode_path(path: &str) -> String {
    path.split('/')
        .map(|segment| utf8_percent_encode(segment, PATH_SET).to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn escape_attr(text: &str) -> String {
    escape_html(text).replace('\'', "&#39;")
}

/// Rewrite relative links and images so they work inside the SPA.
fn rewrite_urls(html: &str, note_path: &str, options: &RenderOptions) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?P<attr>href|src)="(?P<url>[^"]*)""#).expect("attribute regex")
    });
    let dir = note_path
        .rsplit_once('/')
        .map(|(d, _)| d)
        .unwrap_or("")
        .to_string();
    re.replace_all(html, |caps: &regex::Captures| {
        let attr = &caps["attr"];
        let url = &caps["url"];
        let rewritten = rewrite_url(attr, url, &dir, options);
        format!("{attr}=\"{rewritten}\"")
    })
    .into_owned()
}

fn rewrite_url(attr: &str, url: &str, dir: &str, options: &RenderOptions) -> String {
    if url.is_empty()
        || url.starts_with("http://")
        || url.starts_with("https://")
        || url.starts_with("//")
        || url.starts_with('/')
        || url.starts_with('#')
        || url.starts_with("mailto:")
        || url.starts_with("tel:")
        || url.starts_with("data:")
        || url.starts_with("javascript:")
    {
        return url.to_string();
    }
    if attr == "href" && (url.ends_with(".md") || url.contains(".md#")) {
        let (file, anchor) = url.split_once('#').unwrap_or((url, ""));
        let joined = join_rel(dir, file);
        let mut href = format!("#/note/{}", encode_path(&joined));
        if !anchor.is_empty() {
            href.push('#');
            href.push_str(anchor);
        }
        return href;
    }
    let joined = join_rel(dir, url);
    format!("/api/files/{}{}", encode_path(&joined), options.files_query)
}

/// Join a relative URL to the note's directory, resolving `.` and `..` safely.
fn join_rel(dir: &str, target: &str) -> String {
    let mut parts: Vec<String> = dir
        .split('/')
        .filter(|p| !p.is_empty())
        .map(|p| p.to_string())
        .collect();
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other.to_string()),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_wikilinks() {
        let html = render("Hola [[Otra nota|alias]] y [[Falta]]", "a.md", |target| {
            if target == "Otra nota" {
                Some("Carpeta/Otra nota.md".to_string())
            } else {
                None
            }
        });
        assert!(html.contains("#/note/Carpeta/Otra%20nota.md"), "{html}");
        assert!(html.contains(">alias</a>"));
        assert!(html.contains("missing"));
        assert!(html.contains("#/new/Falta"));
    }

    #[test]
    fn rewrites_images() {
        let html = render("![](img/foto.png)", "Carpeta/Nota.md", |_| None);
        assert!(html.contains("/api/files/Carpeta/img/foto.png"));
    }

    #[test]
    fn removes_active_html() {
        let html = render(
            "<script>alert(1)</script><iframe srcdoc=x></iframe><b onclick=x>ok</b>\n\n- [x] hecho",
            "a.md",
            |_| None,
        );
        assert!(
            !html.contains("script") && !html.contains("iframe") && !html.contains("onclick"),
            "{html}"
        );
        assert!(
            html.contains("<b>ok</b>") && html.contains("checkbox"),
            "{html}"
        );
    }

    #[test]
    fn shared_links_stay_inside() {
        let options = RenderOptions {
            files_query: "?brain=s1".into(),
            shared: true,
        };
        let html = render_with("[[Fuera]] ![](a.png)", "n.md", |_| None, &options);
        assert!(
            !html.contains("#/new/") && html.contains("outside"),
            "{html}"
        );
        assert!(html.contains("/api/files/a.png?brain=s1"), "{html}");
    }

    #[test]
    fn does_not_touch_code() {
        let html = render("```\n[[No]]\n```\n\n`[[Tampoco]]`\n", "a.md", |_| None);
        assert!(!html.contains("wikilink"), "{html}");
        assert!(html.contains("[[No]]"));
        assert!(html.contains("[[Tampoco]]"));
    }
}
