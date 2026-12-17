//! HTML-only messages built to make an HTML parser or an HTML-to-text
//! converter slow or its output huge: deep or hidden nesting, wide tables,
//! reopened formatting elements and large inline images. Each is a unit
//! repeated until the HTML reaches the requested size.

/// Every HTML construction.
pub const HTML: [&str; 16] = [
    "lists",
    "quotes",
    "lists16",
    "quotes16",
    "divs",
    "stray_end_tags",
    "end_tags_in_comments",
    "end_tags_in_attributes",
    "end_tags_in_scripts",
    "lists_with_stray_end_tags",
    "quotes_with_stray_end_tags",
    "tables16",
    "wide_table",
    "reopened_formatting",
    "inline_image",
    "inline_images_in_divs",
];

/// An HTML-only message holding the HTML construction `name`, about
/// `bytes` long.
pub fn html_mail(name: &str, bytes: usize) -> (Vec<u8>, String) {
    let html = html(name, bytes);
    let mut raw = b"From:a@pulse.example\nContent-Type:text/html\n\n".to_vec();
    raw.extend_from_slice(html.as_bytes());
    (raw, html)
}

/// The HTML construction `name`, about `bytes` long.
pub fn html(name: &str, bytes: usize) -> String {
    match name {
        "lists" => fill(&"<ul>".repeat(500), "<li>x", bytes),
        "quotes" => fill(&"<blockquote>".repeat(500), "x<br>", bytes),
        "lists16" => fill(&"<ul>".repeat(16), "<li>x", bytes),
        "quotes16" => fill(&"<blockquote>".repeat(16), "x<br>", bytes),
        "divs" => fill("", "<div>", bytes),
        // Nesting that a count of open and end tags does not see.
        "stray_end_tags" => fill("", "<div></b>", bytes),
        "end_tags_in_comments" => fill("", "<div><!--</div>-->", bytes),
        "end_tags_in_attributes" => fill("", "<div><a title=\"</a></div>\">", bytes),
        "end_tags_in_scripts" => fill("", "<div><script></div></script>", bytes),
        "lists_with_stray_end_tags" => fill(&fill("", "<ul></x>", bytes / 2), "<li>x", bytes),
        "quotes_with_stray_end_tags" => {
            fill(&fill("", "<blockquote></x>", bytes / 2), "x<br>", bytes)
        }
        "tables16" => fill(
            &"<table><tr><td>".repeat(15),
            "<table><tr><td>a</td><td>b</td></tr></table>",
            bytes,
        ),
        "wide_table" => fill("<table><tr>", "<td>x</td>", bytes),
        // Formatting elements left open are made again in every block.
        "reopened_formatting" => {
            let open: String = (0..2_000).map(|i| format!("<b id={i}>")).collect();
            fill(&format!("<div>{open}</div>"), "<div>x</div>", bytes)
        }
        "inline_image" => {
            let image = fill("<p>hi</p><img src=\"data:image/png;base64,", "A", bytes - 2);
            image + "\">"
        }
        "inline_images_in_divs" => fill(
            "",
            &format!("<div><img src=\"data:,{}\">", "A".repeat(200)),
            bytes,
        ),
        _ => panic!("unknown HTML construction {name}"),
    }
}

/// `head`, then `unit` as often as fits in `bytes`.
fn fill(head: &str, unit: &str, bytes: usize) -> String {
    let mut html = String::from(head);
    while html.len() + unit.len() <= bytes {
        html.push_str(unit);
    }
    html
}
