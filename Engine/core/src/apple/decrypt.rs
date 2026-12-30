//! FairPlay sample decryption via Temari templates (embedded prefetch + wrapper `/key`).

use std::collections::HashMap;
use std::sync::Mutex;

use temari::rounds::{decrypt, Template};
use temari::template::template_from_json;

use super::hls::PREFETCH_KEY;
use super::wrapper::Wrapper;
use crate::{Error, Result};

const EMBEDDED_PREFETCH: &str = include_str!("../../assets/apple_prefetch_template.json");

pub(crate) struct Decryptor {
    wrapper: Wrapper,
    prefetch: Mutex<Option<Template>>,
    templates: Mutex<HashMap<(String, String), Template>>,
}

impl Decryptor {
    pub fn new(wrapper: Wrapper) -> Self {
        Self { wrapper, prefetch: Mutex::default(), templates: Mutex::default() }
    }

    pub async fn decrypt_sample(&self, adam_id: &str, key_uri: &str, ciphertext: &[u8]) -> Result<Vec<u8>> {
        let template = self.template(adam_id, key_uri).await?;
        Ok(decrypt(&template, ciphertext))
    }

    async fn template(&self, adam_id: &str, uri: &str) -> Result<Template> {
        if uri == PREFETCH_KEY {
            if let Some(cached) = self.prefetch.lock().unwrap().clone() {
                return Ok(cached);
            }
            let built = match embedded_prefetch() {
                Some(template) => template,
                None => self.load_remote("0", PREFETCH_KEY).await?,
            };
            *self.prefetch.lock().unwrap() = Some(built.clone());
            return Ok(built);
        }
        let key = (adam_id.to_owned(), uri.to_owned());
        if let Some(cached) = self.templates.lock().unwrap().get(&key).cloned() {
            return Ok(cached);
        }
        let built = self.load_remote(adam_id, uri).await?;
        self.templates.lock().unwrap().insert(key, built.clone());
        Ok(built)
    }

    async fn load_remote(&self, adam_id: &str, uri: &str) -> Result<Template> {
        let json = self.wrapper.key_template_json(adam_id, uri).await?;
        template_from_json(&json).map_err(|message| Error::Data(message))
    }
}

fn embedded_prefetch() -> Option<Template> {
    template_from_json(EMBEDDED_PREFETCH).ok()
}