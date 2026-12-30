//! The web view of a phone, that nobody sees and where the songs play.

use std::ffi::{c_char, c_void};
use std::sync::{Arc, Mutex};

use surco_core::deck::Browser;
use surco_core::{self as engine, Result};
use tokio::sync::mpsc;

use crate::ffi::{Site, Texts};
use crate::lock;

pub type Open = extern "C" fn(*mut c_void, *const Site);
pub type Run = extern "C" fn(*mut c_void, *const c_char);

/// The page that is open, by its number, and who hears it.
#[derive(Default)]
pub struct Heard {
    page: i64,
    by: Option<mpsc::UnboundedSender<String>>,
}

impl Heard {
    /// Without a text the page is gone. What an old one says does not matter.
    pub fn said(&mut self, page: i64, text: Option<String>) {
        if page == self.page {
            self.by = self.by.take().filter(|by| text.is_some_and(|text| by.send(text).is_ok()));
        }
    }
}

pub struct Phone {
    pub context: *mut c_void,
    pub open: Open,
    pub run: Run,
    pub heard: Arc<Mutex<Heard>>,
}

// SAFETY: the header says that the callbacks come from any thread, and `context` is only for them.
unsafe impl Send for Phone {}

impl Browser for Phone {
    async fn open(&mut self, site: &engine::Site) -> Result<mpsc::UnboundedReceiver<String>> {
        let (by, said) = mpsc::unbounded_channel();
        let page = {
            let mut heard = lock(&self.heard);
            *heard = Heard { page: heard.page + 1, by: Some(by) };
            heard.page
        };
        let mut texts = Texts::default();
        let site = Site { page, address: texts.keep(&site.address), script: texts.keep(site.script), login: texts.keep(&site.login) };
        (self.open)(self.context, &raw const site);
        Ok(said)
    }

    fn run(&mut self, code: &str) -> Result<()> {
        (self.run)(self.context, Texts::default().keep(code));
        Ok(())
    }

    fn close(&mut self) {
        if lock(&self.heard).by.take().is_some() {
            self.forget();
        }
    }

    /// The page keeps its login where it stays after the app closes: there may be one from before.
    fn forget(&mut self) {
        (self.open)(self.context, std::ptr::null());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    extern "C" fn open(emptied: *mut c_void, site: *const Site) {
        if site.is_null() {
            unsafe { *emptied.cast::<u32>() += 1 };
        }
    }
    extern "C" fn run(_: *mut c_void, _: *const c_char) {}

    #[tokio::test]
    async fn what_an_old_page_says_does_not_matter() {
        let site = engine::Site { service: engine::Service::Spotify, address: String::new(), script: "", login: String::new() };
        let heard = Arc::<Mutex<Heard>>::default();
        let mut emptied = 0_u32;
        let mut phone = Phone { context: (&raw mut emptied).cast(), open, run, heard: heard.clone() };
        let say = |page, text: Option<&str>| lock(&heard).said(page, text.map(str::to_owned));
        let mut first = phone.open(&site).await.unwrap();
        say(1, Some("a"));
        assert_eq!(first.recv().await.as_deref(), Some("a"));
        phone.close();
        assert_eq!(first.recv().await, None);
        let mut second = phone.open(&site).await.unwrap();
        say(1, None);
        say(1, Some("b"));
        say(2, Some("c"));
        say(2, None);
        assert_eq!(second.recv().await.as_deref(), Some("c"));
        assert_eq!(second.recv().await, None);
        // That one is gone by itself, and what it kept is still there when somebody signs out.
        phone.close();
        assert_eq!(emptied, 1);
        phone.forget();
        assert_eq!(emptied, 2);
    }
}
