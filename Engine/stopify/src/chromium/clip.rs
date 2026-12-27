//! The looping videos some songs have behind them, taken apart by the browser: once, into pictures,
//! so that nothing decodes video while they show.

use std::time::Duration;

use serde_json::json;
use tokio::sync::oneshot;

use super::Chromium;
use crate::media::{Clip, MOST_FRAMES, RATE};
use crate::{Error, Result};

const LARGEST_VIDEO: usize = 32 << 20;

/// A video on its way to being a [`Clip`].
pub(super) struct Cutting {
    pub video: Vec<u8>,
    pub frames: Vec<Vec<u8>>,
    /// Given why it failed, or nothing.
    pub done: Option<oneshot::Sender<Option<String>>>,
}

impl Chromium {
    /// The pictures of the video at an address [`crate::Engine::canvas`] gave.
    pub async fn clip(&self, url: &str) -> Result<Clip> {
        let url: reqwest::Url = url.parse().map_err(|_| Error::Data("the video has no address".into()))?;
        if url.scheme() != "https" {
            return Err(Error::Data("the video's address is not safe".into()));
        }
        let mut answer = self.shared.http.get(url).send().await?.error_for_status()?;
        let mut video = Vec::new();
        while let Some(chunk) = answer.chunk().await? {
            video.extend_from_slice(&chunk);
            if video.len() > LARGEST_VIDEO {
                return Err(Error::Data("the video is too large".into()));
            }
        }
        self.cut(video).await
    }

    pub(super) async fn cut(&self, video: Vec<u8>) -> Result<Clip> {
        let id = self.ids.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (done, end) = oneshot::channel();
        self.shared.clips.lock().unwrap().insert(id, Cutting { video, frames: Vec::new(), done: Some(done) });
        let forget = Forget(self, id);
        self.wake()?;
        self.send(json!({ "do": "clip", "id": id, "rate": RATE, "most": MOST_FRAMES }));
        let end = tokio::time::timeout(Duration::from_secs(45), end).await;
        let frames = self.shared.clips.lock().unwrap().remove(&id).map(|cutting| cutting.frames).unwrap_or_default();
        drop(forget);
        match end {
            Ok(Ok(None)) if !frames.is_empty() => Ok(Clip { frames }),
            Ok(Ok(Some(why))) => Err(Error::Data(why)),
            _ => Err(Error::Data("the browser did not give the video's pictures".into())),
        }
    }
}

/// Lets go of a video nobody waits for any more; the page stops at its next picture.
struct Forget<'a>(&'a Chromium, u64);

impl Drop for Forget<'_> {
    fn drop(&mut self) {
        self.0.shared.clips.lock().unwrap().remove(&self.1);
    }
}
