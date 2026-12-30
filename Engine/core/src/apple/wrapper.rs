//! HTTP client for AppleMusicDecrypt wrapper-lite (`GET /m3u8`, `GET /key`, `GET /status`).

use reqwest::{Client, StatusCode, Url};
use serde_json::Value;

use crate::{Error, Result};

#[derive(Clone)]
pub(crate) struct Wrapper {
    base: Url,
    http: Client,
}

impl Wrapper {
    pub fn new(http: Client, host: &str, secure: bool) -> Result<Self> {
        let scheme = if secure { "https" } else { "http" };
        let trimmed = host.trim().trim_start_matches("http://").trim_start_matches("https://");
        let base = Url::parse(&format!("{scheme}://{trimmed}")).map_err(|error| Error::Data(error.to_string()))?;
        Ok(Self { base, http })
    }

    pub async fn ping(&self) -> Result<()> {
        let status = self.status().await?;
        let regions = status.get("regions").and_then(|value| value.as_array());
        if regions.is_none_or(|list| list.is_empty()) {
            return Err(Error::Data("wrapper-lite has no Apple Music login".into()));
        }
        Ok(())
    }

    pub async fn status(&self) -> Result<Value> {
        self.get("/status", &[]).await
    }

    pub async fn m3u8(&self, adam_id: &str) -> Result<String> {
        let data = self.get("/m3u8", &[("adamId", adam_id)]).await?;
        text_field(&data, "m3u8")
    }

    /// JSON text for `temari::template::template_from_json`.
    pub async fn key_template_json(&self, adam_id: &str, uri: &str) -> Result<String> {
        let data = self.get("/key", &[("adamId", adam_id), ("uri", uri)]).await?;
        serde_json::to_string(&data).map_err(|error| Error::Data(error.to_string()))
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value> {
        let url = self.base.join(path.trim_start_matches('/')).map_err(|error| Error::Data(error.to_string()))?;
        let answer = self.http.get(url).query(query).send().await?;
        decode(path, answer).await
    }
}

async fn decode(path: &str, answer: reqwest::Response) -> Result<Value> {
    let status = answer.status();
    let body = answer.text().await.unwrap_or_default();
    if status == StatusCode::NOT_FOUND {
        return Err(Error::Data(format!("wrapper endpoint {path} is not available (HTTP 404)")));
    }
    let payload: Value = serde_json::from_str(&body).map_err(|_| Error::Data(format!("wrapper returned non-JSON on {path}")))?;
    let Some(code) = payload.get("code") else {
        return Err(Error::Data(format!("wrapper envelope on {path} has no code field")));
    };
    if code.as_i64() != Some(0) {
        let msg = payload.get("msg").and_then(|value| value.as_str()).unwrap_or("wrapper error");
        return Err(Error::Data(msg.into()));
    }
    Ok(payload.get("data").cloned().unwrap_or(Value::Null))
}

fn text_field(data: &Value, key: &str) -> Result<String> {
    data.get(key)
        .and_then(|value| value.as_str())
        .map(str::to_owned)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| Error::Data(format!("wrapper data missing {key}")))
}