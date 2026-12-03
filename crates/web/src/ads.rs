//! The operator's ads: three slots, each in a locked box (SPEC §3). An ad
//! runs as a site of its own: it can't see or change the page around it.

use crate::look::{LookError, LookFiles, read};

/// What an ad may do: run scripts, and open what is clicked in a new tab.
/// Never "allow-same-origin", nor anything that moves the reader's page.
const SANDBOX: &str = "allow-scripts allow-popups allow-popups-to-escape-sandbox";

/// What an ad may load. Only our own pages may hold the box.
const LOADS: &str = "default-src https: data: blob: 'unsafe-inline' 'unsafe-eval'; \
                     object-src 'none'; base-uri 'none'; form-action 'none'; \
                     frame-ancestors 'self'";

/// Each slot's HTML. An empty one is off.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ads {
    pub top: String,
    pub side: String,
    pub bottom: String,
}

impl Ads {
    pub fn load(files: &LookFiles) -> Result<Ads, LookError> {
        Ok(Ads {
            top: read(files.ad_top.as_deref())?,
            side: read(files.ad_side.as_deref())?,
            bottom: read(files.ad_bottom.as_deref())?,
        })
    }

    pub fn any(&self) -> bool {
        ["top", "side", "bottom"]
            .iter()
            .any(|slot| self.html(slot).is_some())
    }

    /// The operator's HTML for this slot, if it is on.
    pub fn html(&self, slot: &str) -> Option<&str> {
        let html = match slot {
            "top" => &self.top,
            "side" => &self.side,
            "bottom" => &self.bottom,
            _ => return None,
        };
        (!html.trim().is_empty()).then_some(html.as_str())
    }

    /// The box for this slot, or nothing if it is off.
    pub fn frame(&self, path: &str, slot: &str) -> String {
        if self.html(slot).is_none() {
            return String::new();
        }
        format!(
            "<aside class=\"ad ad-{slot}\" aria-label=\"Ad\"><span class=\"quiet\">Ad</span>\
             <iframe src=\"{path}/ad/{slot}\" title=\"Ad\" sandbox=\"{SANDBOX}\" \
             referrerpolicy=\"no-referrer\"></iframe></aside>\n"
        )
    }
}

/// What goes in the box. Plain links open in a new tab.
pub fn document(html: &str) -> String {
    format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>Ad</title>\n<base target=\"_blank\">\n\
         <style>body {{ margin: 0 }}</style>\n</head>\n<body>\n{html}\n</body>\n</html>\n"
    )
}

/// The box's rules, sent with the ad too, so it is as locked on its own.
pub fn csp() -> String {
    format!("sandbox {SANDBOX}; {LOADS}")
}
