//! Where best runs are kept, and the browser's address bar (Step 4).
//!
//! A best run is stored as the text a share link carries for its tape
//! ([`cc_share::encode_tape`]), under the fingerprint of its course. Editing a course
//! changes the fingerprint, so its old runs are simply not found, instead of racing a
//! ghost on a course it was never recorded on. Whatever is read back is untrusted:
//! the caller decodes it, checks it and replays it like any other tape.

use std::path::PathBuf;

use bevy::prelude::*;

// ANCHOR: store
/// Where best runs live.
#[derive(Resource, Clone, Debug)]
pub enum Store {
    /// Keep nothing (`--fresh`, tests, screenshots).
    Off,
    /// One small file per course in this directory (native).
    Dir(PathBuf),
    /// The browser's `localStorage` (web).
    Browser,
}

fn key(fingerprint: u64) -> String {
    format!("cc-best-{fingerprint:016x}")
}

impl Store {
    /// The default for this platform: `~/.conquer-course/` natively, `localStorage`
    /// in a browser.
    pub fn default_for_platform() -> Store {
        if cfg!(target_arch = "wasm32") {
            return Store::Browser;
        }
        match std::env::home_dir() {
            Some(home) => Store::Dir(home.join(".conquer-course")),
            None => Store::Off,
        }
    }

    pub fn load(&self, fingerprint: u64) -> Option<String> {
        self.get(&key(fingerprint))
    }

    pub fn save(&self, fingerprint: u64, code: &str) {
        if let Err(e) = self.set(&key(fingerprint), code) {
            warn!("cannot keep the best run: {e}");
        }
    }

    /// The text kept under `key` (a file name natively): best runs, and since Step
    /// 9 your name on the server.
    pub fn get(&self, key: &str) -> Option<String> {
        let text = match self {
            Store::Off => None,
            Store::Dir(dir) => std::fs::read_to_string(dir.join(key)).ok(),
            Store::Browser => web::get(key),
        }?;
        Some(text.trim().to_string())
    }

    pub fn set(&self, key: &str, text: &str) -> Result<(), String> {
        match self {
            Store::Off => Ok(()),
            Store::Dir(dir) => std::fs::create_dir_all(dir)
                .and_then(|()| std::fs::write(dir.join(key), text))
                .map_err(|e| format!("{}: {e}", dir.display())),
            Store::Browser => web::set(key, text),
        }
    }
}
// ANCHOR_END: store

// ANCHOR: address_bar
/// The page's query string (`?course=...`), in a browser.
pub fn page_query() -> Option<String> {
    web::query()
}

/// The page's origin (`http://host:port`), in a browser: where `cc-server --web`
/// serves both the game and the API.
pub fn page_origin() -> Option<String> {
    web::origin()
}

/// Put a share link's query string in the browser's address bar, without reloading:
/// the address bar then always holds a link to the run worth sharing. Natively this
/// does nothing; the link is printed instead.
pub fn show_in_address_bar(query: &str) {
    web::set_query(query);
}
// ANCHOR_END: address_bar

// ANCHOR: web
#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::JsValue;

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    pub fn get(key: &str) -> Option<String> {
        storage()?.get_item(key).ok()?
    }

    pub fn set(key: &str, value: &str) -> Result<(), String> {
        let storage = storage().ok_or("no localStorage")?;
        storage
            .set_item(key, value)
            .map_err(|e| format!("localStorage: {e:?}"))
    }

    pub fn query() -> Option<String> {
        web_sys::window()?.location().search().ok()
    }

    pub fn origin() -> Option<String> {
        web_sys::window()?.location().origin().ok()
    }

    pub fn set_query(query: &str) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let path = window.location().pathname().unwrap_or_default();
        if let Ok(history) = window.history() {
            let url = format!("{path}{query}");
            let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&url));
        }
    }
}

/// Natively there is no browser: nothing to read, nothing to show.
#[cfg(not(target_arch = "wasm32"))]
mod web {
    pub fn get(_key: &str) -> Option<String> {
        None
    }

    pub fn set(_key: &str, _value: &str) -> Result<(), String> {
        Err("localStorage exists only in a browser".to_string())
    }

    pub fn query() -> Option<String> {
        None
    }

    pub fn origin() -> Option<String> {
        None
    }

    pub fn set_query(_query: &str) {}
}
// ANCHOR_END: web
