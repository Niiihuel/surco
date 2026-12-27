//! Songs kept on disk, in the folders the Android app already uses: `downloads/<id>/audio.mp4`,
//! `metadata.json` and `cover.jpg`. The audio stays encrypted, so playing it asks for a licence.

use std::path::PathBuf;
use std::sync::Arc;

use tokio::io::AsyncWriteExt as _;
use tokio::sync::{Semaphore, watch};
use tokio::task::AbortHandle;

use crate::models::Track;
use crate::{Engine, Error, Result};

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Queued,
    /// 0 to 1.
    Running(f32),
    Failed(String),
}

/// A download that has not ended well yet.
#[derive(Clone, Debug)]
pub struct Job {
    pub track: Track,
    pub progress: Progress,
    task: AbortHandle,
}

impl Engine {
    /// A song's folder. Ids come from Spotify and become a path, so only plain ones are taken.
    fn download_dir(&self, id: &str) -> Option<PathBuf> {
        let plain = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric());
        plain.then(|| self.config.data_dir.join("downloads").join(id))
    }

    /// The file of a downloaded song.
    pub fn downloaded(&self, id: &str) -> Option<PathBuf> {
        self.download_dir(id).map(|dir| dir.join("audio.mp4")).filter(|path| path.is_file())
    }

    pub fn downloads(&self) -> Vec<Track> {
        let folders = std::fs::read_dir(self.config.data_dir.join("downloads")).into_iter().flatten().flatten();
        folders
            .filter_map(|folder| {
                let track: Track = serde_json::from_slice(&std::fs::read(folder.path().join("metadata.json")).ok()?).ok()?;
                self.downloaded(&track.id)?;
                Some(track)
            })
            .collect()
    }

    pub fn delete_download(&self, id: &str) -> Result<()> {
        match self.download_dir(id) {
            Some(dir) if dir.is_dir() => Ok(std::fs::remove_dir_all(dir)?),
            _ => Ok(()),
        }
    }
}

/// Downloads songs, two at a time.
pub struct Downloads {
    engine: Arc<Engine>,
    jobs: watch::Sender<Vec<Job>>,
    slots: Semaphore,
}

impl Downloads {
    pub fn new(engine: Arc<Engine>) -> Arc<Self> {
        Arc::new(Self { engine, jobs: watch::Sender::default(), slots: Semaphore::new(2) })
    }

    /// Waiting, running and failed downloads, oldest first. One leaves the list when it is done.
    pub fn jobs(&self) -> watch::Receiver<Vec<Job>> {
        self.jobs.subscribe()
    }

    /// Adds a song, unless it is here or on its way. A failed one is tried again.
    pub fn add(self: &Arc<Self>, track: Track) {
        if self.engine.downloaded(&track.id).is_some() {
            return;
        }
        self.jobs.send_modify(|jobs| {
            if jobs.iter().any(|job| job.track.id == track.id && !matches!(job.progress, Progress::Failed(_))) {
                return;
            }
            jobs.retain(|job| job.track.id != track.id);
            let task = tokio::spawn(self.clone().run(track.clone())).abort_handle();
            jobs.push(Job { track, progress: Progress::Queued, task });
        });
    }

    /// Stops a download, or takes a failed one off the list.
    pub fn cancel(&self, id: &str) {
        self.jobs.send_modify(|jobs| {
            jobs.retain(|job| {
                let other = job.track.id != id;
                if !other {
                    job.task.abort();
                }
                other
            });
        });
    }

    async fn run(self: Arc<Self>, track: Track) {
        let _slot = self.slots.acquire().await.expect("never closed");
        let mut result = self.fetch(&track).await;
        if result.is_err() {
            // Mostly an address that expired: the second try asks for a new one.
            result = self.fetch(&track).await;
        }
        match result {
            Ok(()) => self.jobs.send_modify(|jobs| jobs.retain(|job| job.track.id != track.id)),
            Err(error) => self.set(&track.id, Progress::Failed(error.to_string())),
        }
    }

    fn set(&self, id: &str, progress: Progress) {
        self.jobs.send_modify(|jobs| {
            if let Some(job) = jobs.iter_mut().find(|job| job.track.id == id) {
                job.progress = progress;
            }
        });
    }

    async fn fetch(&self, track: &Track) -> Result<()> {
        self.set(&track.id, Progress::Running(0.0));
        let dir = self.engine.download_dir(&track.id).ok_or_else(|| Error::Data("this cannot be downloaded".into()))?;
        let url = self.engine.remote_url(track).await?;
        tokio::fs::create_dir_all(&dir).await?;
        let mut answer = self.engine.http.get(url).header("User-Agent", crate::BROWSER).send().await?.error_for_status()?;
        let total = answer.content_length();
        let part = dir.join("audio.mp4.tmp");
        let mut file = tokio::fs::File::create(&part).await?;
        let mut read = 0;
        while let Some(chunk) = answer.chunk().await? {
            file.write_all(&chunk).await?;
            read += chunk.len() as u64;
            if let Some(total) = total {
                self.set(&track.id, Progress::Running(read as f32 / total as f32));
            }
        }
        if read == 0 || total.is_some_and(|total| total != read) {
            return Err(Error::Network(format!("the download was cut at {read} bytes")));
        }
        file.sync_all().await?;
        // Without its cover a song still plays.
        if let Some(cover) = &track.cover_url
            && let Ok(answer) = self.engine.http.get(cover).send().await.and_then(reqwest::Response::error_for_status)
            && let Ok(bytes) = answer.bytes().await
        {
            tokio::fs::write(dir.join("cover.jpg"), bytes).await?;
        }
        tokio::fs::write(dir.join("metadata.json"), serde_json::to_vec(track)?).await?;
        // Last: a song is downloaded when its audio has its final name.
        tokio::fs::rename(part, dir.join("audio.mp4")).await?;
        Ok(())
    }
}
