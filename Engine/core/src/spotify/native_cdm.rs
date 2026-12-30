//! Uses the Widevine CDM library that Chromium, Chrome or Brave already installed on this computer
//! through its official C++ module interface, so Spotify AAC downloads do not need a `.wvd` file.
//! No device key is extracted and the CDM binary itself is never shipped by Surco.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use cdm_host::CdmHost;

use crate::{Error, Result};

const CALL_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) struct CdmSampleTask {
    pub data: Vec<u8>,
    pub kid: [u8; 16],
    pub iv: Vec<u8>,
    pub subs: Vec<(u32, u32)>,
    pub cbcs: Option<(u32, u32)>,
}

enum Command {
    UsableKids(mpsc::Sender<Vec<[u8; 16]>>),
    Challenge(Vec<u8>, mpsc::Sender<std::result::Result<Vec<u8>, String>>),
    Update(Vec<u8>, mpsc::Sender<std::result::Result<(), String>>),
    Batch(Vec<CdmSampleTask>, mpsc::Sender<std::result::Result<Vec<Vec<u8>>, String>>),
}

/// Handle to the process's single Widevine CDM worker. Safe to clone and use from blocking tasks.
#[derive(Clone)]
pub(crate) struct NativeCdm {
    tx: Arc<mpsc::Sender<Command>>,
}

static SHARED: OnceLock<NativeCdm> = OnceLock::new();

impl NativeCdm {
    /// Opens the system CDM once per process on its own thread, or reuses the open one.
    pub(crate) fn shared() -> Result<Self> {
        if let Some(cdm) = SHARED.get() {
            return Ok(cdm.clone());
        }
        let path = locate_library().ok_or_else(|| {
            Error::Data(
                "Spotify's Ogg key was refused, and this computer has no Chromium/Chrome/Brave Widevine module to download AAC with."
                    .into(),
            )
        })?;
        let cdm = Self::start(path)?;
        let _ = SHARED.set(cdm.clone());
        Ok(cdm)
    }

    fn start(path: PathBuf) -> Result<Self> {
        let (tx, rx) = mpsc::channel::<Command>();
        let (ready_tx, ready_rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("spotify-widevine-cdm".into())
            .spawn(move || match CdmHost::open(&path) {
                Ok(cdm) => {
                    let _ = ready_tx.send(Ok(()));
                    run_worker(cdm, rx);
                }
                Err(error) => {
                    let _ = ready_tx.send(Err(error.to_string()));
                }
            })
            .map_err(|error| Error::Data(error.to_string()))?;
        ready_rx
            .recv_timeout(CALL_TIMEOUT)
            .map_err(|_| Error::Data("the system Widevine module took too long to start".into()))?
            .map_err(|error| Error::Data(format!("the system Widevine module could not start: {error}")))?;
        Ok(Self { tx: Arc::new(tx) })
    }

    pub(crate) fn challenge(&self, pssh_box: &[u8]) -> Result<Vec<u8>> {
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(Command::Challenge(pssh_box.to_vec(), tx))
            .map_err(|_| Error::Data("the Widevine module worker stopped".into()))?;
        rx.recv_timeout(CALL_TIMEOUT)
            .map_err(|_| Error::Network("Widevine challenge timed out".into()))?
            .map_err(Error::Data)
    }

    pub(crate) fn update(&self, license: &[u8]) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        self.tx
            .send(Command::Update(license.to_vec(), tx))
            .map_err(|_| Error::Data("the Widevine module worker stopped".into()))?;
        rx.recv_timeout(CALL_TIMEOUT)
            .map_err(|_| Error::Network("Widevine license update timed out".into()))?
            .map_err(|error| Error::Data(format!("Spotify's Widevine license did not open in the browser module: {error}")))
    }

    pub(crate) fn usable_key_ids(&self) -> Result<Vec<[u8; 16]>> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Command::UsableKids(tx)).map_err(|_| Error::Data("the Widevine module worker stopped".into()))?;
        rx.recv_timeout(CALL_TIMEOUT).map_err(|_| Error::Data("Widevine key list timed out".into()))
    }

    /// Decrypts a batch of samples serially on the CDM worker thread in one message exchange.
    pub(crate) fn decrypt_batch(&self, tasks: Vec<CdmSampleTask>) -> Result<Vec<Vec<u8>>> {
        let (tx, rx) = mpsc::channel();
        self.tx.send(Command::Batch(tasks, tx)).map_err(|_| Error::Data("the Widevine module worker stopped".into()))?;
        rx.recv_timeout(Duration::from_secs(180))
            .map_err(|_| Error::Network("Widevine batch decrypt timed out".into()))?
            .map_err(|error| Error::Data(format!("Widevine could not open an audio sample: {error}")))
    }
}

fn run_worker(cdm: CdmHost, rx: mpsc::Receiver<Command>) {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Command::UsableKids(tx) => {
                let _ = tx.send(cdm.usable_key_ids());
            }
            Command::Challenge(pssh, tx) => {
                let _ = tx.send(cdm.challenge(&pssh).map_err(|error| error.to_string()));
            }
            Command::Update(license, tx) => {
                let _ = tx.send(cdm.update(&license).map_err(|error| error.to_string()));
            }
            Command::Batch(tasks, tx) => {
                let jobs: Vec<cdm_host::BatchJob> = tasks.iter().map(|task| cdm_host::BatchJob {
                    data: &task.data,
                    key_id: &task.kid,
                    iv: &task.iv,
                    subsamples: &task.subs,
                    is_cbcs: task.cbcs.is_some(),
                    pattern: task.cbcs.unwrap_or((0, 0)),
                }).collect();
                let answer = cdm.decrypt_batch(&jobs).map_err(|error| error.to_string());
                let _ = tx.send(answer);
            }
        }
    }
}

fn locate_library() -> Option<PathBuf> {
    if let Some(found) = cdm_host::vendor::locate_system_cdm() {
        return Some(found);
    }
    #[cfg(target_os = "linux")]
    {
        return [
            "/usr/lib/chromium/libwidevinecdm.so",
            "/usr/lib/chromium-browser/libwidevinecdm.so",
            "/usr/lib64/chromium/libwidevinecdm.so",
        ]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file());
    }
    #[cfg(not(target_os = "linux"))]
    None
}

const WIDEVINE_SYSTEM_ID: [u8; 16] = [
    0xed, 0xef, 0x8b, 0xa9, 0x79, 0xd6, 0x4a, 0xce, 0xa3, 0xc8, 0x27, 0xdc, 0xd5, 0x1d, 0x21, 0xed,
];

/// The full ISO BMFF `pssh` box bytes that `CreateSessionAndGenerateRequest(kCenc)` expects.
/// Passes an existing box through, and wraps a raw `WidevinePsshData` protobuf or bare 16-byte KID.
pub(crate) fn ensure_pssh_box(raw: &[u8]) -> Vec<u8> {
    if raw.len() >= 32 && raw.get(4..8) == Some(b"pssh") {
        return raw.to_vec();
    }
    let mut payload = Vec::new();
    if raw.len() == 16 && raw.first() != Some(&0x08) {
        payload.extend_from_slice(&[0x08, 0x01, 0x12, 0x10]);
        payload.extend_from_slice(raw);
    } else {
        payload.extend_from_slice(raw);
    }
    let size = 32u32 + payload.len() as u32;
    let mut out = Vec::with_capacity(size as usize);
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(b"pssh");
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&WIDEVINE_SYSTEM_ID);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&payload);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pssh_box_wraps_kids_and_raw_data_and_keeps_boxes() {
        let raw_kid = [9u8; 16];
        let boxed = ensure_pssh_box(&raw_kid);
        assert_eq!(u32::from_be_bytes(boxed[..4].try_into().unwrap()) as usize, boxed.len());
        assert_eq!(&boxed[4..8], b"pssh");
        assert!(boxed.windows(16).any(|w| w == raw_kid));

        let bare = ensure_pssh_box(&[0x08, 0x01]);
        assert_eq!(&bare[bare.len() - 2..], &[0x08, 0x01]);

        assert_eq!(ensure_pssh_box(&boxed), boxed);
    }
}
