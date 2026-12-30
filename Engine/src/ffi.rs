//! The types of `include/MusicEngine.h`.

use std::ffi::{CStr, CString, c_char, c_void};

use crate::page::Page;

/// What a callback points to, until it returns.
#[derive(Default)]
pub struct Texts(Vec<CString>);

impl Texts {
    pub fn keep(&mut self, text: &str) -> *const c_char {
        let text = CString::new(text.replace('\0', "")).unwrap_or_default();
        let at = text.as_ptr();
        self.0.push(text);
        at
    }
}

/// Empty for null.
///
/// # Safety
///
/// Otherwise `text` ends in a zero and lives until this returns.
pub unsafe fn text(text: *const c_char) -> String {
    if text.is_null() { String::new() } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() }
}

#[repr(C)]
pub struct FfiItem {
    address: *const c_char,
    name: *const c_char,
    subtitle: *const c_char,
    cover: *const c_char,
    detail: *const c_char,
    album_address: *const c_char,
    artist_address: *const c_char,
    kind: u32,
    color: u32,
    milliseconds: u64,
    enabled: bool,
    favorite: bool,
    explicit: bool,
    offline: bool,
    external_file: bool,
}

#[repr(C)]
pub struct FfiSection {
    title: *const c_char,
    look: u32,
    items: *const FfiItem,
    count: usize,
}

#[repr(C)]
pub struct FfiPage {
    error: *const c_char,
    title: *const c_char,
    subtitle: *const c_char,
    detail: *const c_char,
    description: *const c_char,
    cover: *const c_char,
    sections: *const FfiSection,
    count: usize,
    saved: bool,
}

#[repr(C)]
pub struct State {
    pub address: *const c_char,
    pub title: *const c_char,
    pub artist: *const c_char,
    pub cover: *const c_char,
    pub error: *const c_char,
    pub position: u64,
    pub duration: u64,
    pub queue: u64,
    pub album: *const c_char,
    pub album_address: *const c_char,
    pub artist_address: *const c_char,
    pub volume: f32,
    pub playing: bool,
    pub buffering: bool,
    pub shuffle: bool,
    pub repeat: bool,
    pub autoplay: bool,
    pub favorite: bool,
    pub library: bool,
    pub update: f32,
    pub avatar: *const c_char,
    pub service: *const c_char,
    pub downloads: u64,
    pub can_download: bool,
    pub format: *const c_char,
    pub quality: u32,
}

#[repr(C)]
pub struct Site {
    pub page: i64,
    pub address: *const c_char,
    pub script: *const c_char,
    pub login: *const c_char,
}

#[repr(C)]
pub struct Configuration {
    pub data_directory: *const c_char,
    pub language: *const c_char,
    pub translation: *const c_char,
    pub context: *mut c_void,
    pub page: extern "C" fn(*mut c_void, u64, *const FfiPage),
    pub picture: extern "C" fn(*mut c_void, u64, *const u8, usize),
    pub done: extern "C" fn(*mut c_void, u64, *const c_char, *const c_char),
    pub state: extern "C" fn(*mut c_void, *const State),
    pub open: Option<crate::sound::Open>,
    pub run: Option<crate::sound::Run>,
}

/// The callbacks, for any thread.
#[derive(Clone, Copy)]
pub struct Host {
    pub context: *mut c_void,
    pub page: extern "C" fn(*mut c_void, u64, *const FfiPage),
    pub picture: extern "C" fn(*mut c_void, u64, *const u8, usize),
    pub done: extern "C" fn(*mut c_void, u64, *const c_char, *const c_char),
    pub state: extern "C" fn(*mut c_void, *const State),
}

// SAFETY: the header says that they come from any thread, and `context` is only for them.
unsafe impl Send for Host {}
unsafe impl Sync for Host {}

impl Host {
    pub fn finish(&self, request: u64, result: Result<String, String>) {
        let mut texts = Texts::default();
        let (error, answer) = match &result {
            Ok(answer) => ("", answer.as_str()),
            Err(error) => (error.as_str(), ""),
        };
        (self.done)(self.context, request, texts.keep(error), texts.keep(answer));
    }

    pub fn show(&self, request: u64, page: &Page, error: &str) {
        let mut texts = Texts::default();
        let mut rows = Vec::new();
        for part in &page.parts {
            rows.push(
                part.rows
                    .iter()
                    .map(|row| FfiItem {
                        address: texts.keep(&row.address),
                        name: texts.keep(&row.name),
                        subtitle: texts.keep(&row.subtitle),
                        cover: texts.keep(row.cover.as_deref().unwrap_or_default()),
                        detail: texts.keep(&row.detail),
                        album_address: texts.keep(&row.album),
                        artist_address: texts.keep(&row.artist),
                        kind: row.kind as u32,
                        color: row.color,
                        milliseconds: row.milliseconds,
                        enabled: row.enabled,
                        favorite: row.favorite,
                        explicit: row.explicit,
                        offline: row.offline,
                        external_file: row.external_file,
                    })
                    .collect::<Vec<_>>(),
            );
        }
        let sections: Vec<_> = page
            .parts
            .iter()
            .zip(&rows)
            .map(|(part, rows)| FfiSection {
                title: texts.keep(&part.title),
                look: part.shape as u32,
                items: rows.as_ptr(),
                count: rows.len(),
            })
            .collect();
        let shown = FfiPage {
            error: texts.keep(error),
            title: texts.keep(&page.title),
            subtitle: texts.keep(&page.subtitle),
            detail: texts.keep(&page.detail),
            description: texts.keep(&page.description),
            cover: texts.keep(page.cover.as_deref().unwrap_or_default()),
            sections: sections.as_ptr(),
            count: sections.len(),
            saved: page.saved,
        };
        (self.page)(self.context, request, &raw const shown);
    }
}
