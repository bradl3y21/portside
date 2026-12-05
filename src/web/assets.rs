//! Files embedded in the release binary.
//!
//! Debug builds read `ui-web/` from disk instead (see `web::load`), so only the
//! release path needs these. Adding a file to `ui-web/` means adding an arm.

pub fn get(path: &str) -> Option<&'static [u8]> {
    Some(match path {
        "index.html" => include_bytes!("../../ui-web/index.html").as_slice(),
        "app.css" => include_bytes!("../../ui-web/app.css").as_slice(),
        "app.js" => include_bytes!("../../ui-web/app.js").as_slice(),
        "code.js" => include_bytes!("../../ui-web/code.js").as_slice(),
        "chat.html" => include_bytes!("../../ui-web/chat.html").as_slice(),
        "chat.css" => include_bytes!("../../ui-web/chat.css").as_slice(),
        "chat-window.js" => include_bytes!("../../ui-web/chat-window.js").as_slice(),
        "cat.js" => include_bytes!("../../ui-web/cat.js").as_slice(),
        "cat-clips.js" => include_bytes!("../../ui-web/cat-clips.js").as_slice(),
        _ => return None,
    })
}
