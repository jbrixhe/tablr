//! The look every email shares: the Restaurant's name on top, a short text,
//! the Booking's details, one button, and the Restaurant's contact details at
//! the bottom. HTML with inline styles (what email clients understand), and
//! the same in plain text.

/// An email's content, before it becomes HTML and text.
pub(crate) struct Content<'a> {
    pub restaurant: &'a str,
    /// The greeting; none in the Restaurant's own emails.
    pub hello: Option<String>,
    /// Paragraphs before the details.
    pub lead: Vec<String>,
    /// Lines describing the Booking.
    pub details: Vec<String>,
    pub button: Option<(&'a str, String)>,
    /// Titled paragraphs after the button, e.g. the Cancellation Policy.
    pub notes: Vec<(Option<&'a str>, String)>,
    /// Address, phone and the reply hint.
    pub footer: Vec<String>,
}

impl Content<'_> {
    pub fn html(&self) -> String {
        let mut h = String::new();
        h.push_str(
            r#"<!doctype html><html><body style="margin:0;padding:24px 12px;background:#f4f4f5;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Arial,sans-serif;color:#18181b">"#,
        );
        h.push_str(r#"<table role="presentation" width="100%" cellspacing="0" cellpadding="0"><tr><td align="center">"#);
        h.push_str(r#"<table role="presentation" width="100%" cellspacing="0" cellpadding="0" style="max-width:560px;background:#ffffff;border-radius:12px"><tr><td style="padding:32px">"#);
        h.push_str(&format!(
            r#"<p style="margin:0 0 24px;font-size:20px;font-weight:600">{}</p>"#,
            escape(self.restaurant)
        ));
        if let Some(hello) = &self.hello {
            h.push_str(&paragraph(hello));
        }
        for p in &self.lead {
            h.push_str(&paragraph(p));
        }
        if !self.details.is_empty() {
            h.push_str(r#"<div style="margin:24px 0;padding:16px 20px;border-radius:8px;background:#f4f4f5;font-size:16px;line-height:1.6">"#);
            for (i, line) in self.details.iter().enumerate() {
                let weight = if i == 0 { "600" } else { "400" };
                h.push_str(&format!(
                    r#"<div style="font-weight:{weight}">{}</div>"#,
                    escape(line)
                ));
            }
            h.push_str("</div>");
        }
        if let Some((label, url)) = &self.button {
            h.push_str(&format!(
                r#"<p style="margin:24px 0"><a href="{}" style="display:inline-block;padding:12px 20px;border-radius:8px;background:#18181b;color:#ffffff;text-decoration:none;font-weight:600">{}</a></p>"#,
                escape(url),
                escape(label)
            ));
        }
        for (title, text) in &self.notes {
            if let Some(title) = title {
                h.push_str(&format!(
                    r#"<p style="margin:16px 0 4px;font-size:14px;font-weight:600">{}</p>"#,
                    escape(title)
                ));
            }
            h.push_str(&format!(
                r#"<p style="margin:0 0 12px;font-size:14px;line-height:1.5;white-space:pre-line">{}</p>"#,
                escape(text)
            ));
        }
        if !self.footer.is_empty() {
            h.push_str(r#"<hr style="margin:24px 0 16px;border:0;border-top:1px solid #e4e4e7">"#);
            for line in &self.footer {
                h.push_str(&format!(
                    r#"<p style="margin:0;font-size:13px;line-height:1.5;color:#71717a">{}</p>"#,
                    escape(line)
                ));
            }
        }
        h.push_str("</td></tr></table></td></tr></table></body></html>");
        h
    }

    pub fn text(&self) -> String {
        let mut t = vec![];
        if let Some(hello) = &self.hello {
            t.push(hello.clone());
            t.push(String::new());
        }
        for p in &self.lead {
            t.push(p.clone());
            t.push(String::new());
        }
        if !self.details.is_empty() {
            t.extend(self.details.iter().cloned());
            t.push(String::new());
        }
        if let Some((label, url)) = &self.button {
            t.push(format!("{label}: {url}"));
            t.push(String::new());
        }
        for (title, text) in &self.notes {
            if let Some(title) = title {
                t.push(format!("{title}:"));
            }
            t.push(text.clone());
            t.push(String::new());
        }
        if !self.footer.is_empty() {
            t.push("--".into());
            t.push(self.restaurant.to_owned());
            t.extend(self.footer.iter().cloned());
        }
        t.join("\n").trim_end().to_owned() + "\n"
    }
}

fn paragraph(text: &str) -> String {
    format!(
        r#"<p style="margin:0 0 12px;font-size:16px;line-height:1.5">{}</p>"#,
        escape(text)
    )
}

/// HTML-escapes text for an element or a double-quoted attribute.
pub(crate) fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}
