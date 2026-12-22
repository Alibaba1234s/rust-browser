const INDEX_HTML: &str = include_str!("../../../ui/index.html");
const STYLES_CSS: &str = include_str!("../../../ui/styles.css");
const APP_JS: &str = include_str!("../../../ui/app.js");

/// Builds the complete self-contained HTML document for the Chrome Shell WebView2
/// by inlining `ui/styles.css` and `ui/app.js` into `ui/index.html`.
pub fn build_chrome_html() -> String {
    let style_tag = format!("<style>\n{STYLES_CSS}\n</style>");
    let script_tag = format!("<script>\n{APP_JS}\n</script>");

    let with_style = INDEX_HTML.replacen(
        r#"<link rel="stylesheet" href="styles.css">"#,
        &style_tag,
        1,
    );
    with_style.replacen(r#"<script src="app.js"></script>"#, &script_tag, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_html_inlines_assets() {
        let html = build_chrome_html();
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("<style>"));
        assert!(html.contains("<script>"));
        assert!(!html.contains(r#"<link rel="stylesheet" href="styles.css">"#));
        assert!(!html.contains(r#"<script src="app.js"></script>"#));
    }
}
