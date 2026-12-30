//! Safe Rust wrapper over the C++ Widevine-CDM host shim.
//!
//! Drives the system `libwidevinecdm.so` through its official interface to
//! generate license challenges and decrypt CENC — without extracting any keys
//! (the CDM keeps its device key sealed; we only use the public ABI).
//!
//! Two ways to get a [`CdmHost`]:
//! * [`CdmHost::open`] — you supply the path to a `libwidevinecdm.so`.
//! * [`CdmHost::install_or_open`] — ensure a CDM exists under a directory you
//!   choose (copying one from an installed Chromium-family app, or — with the
//!   `download` feature — fetching it from Google), then open it.

use std::ffi::CString;
use std::marker::PhantomData;
use std::os::raw::{c_char, c_int};
use std::path::Path;

#[repr(C)]
pub struct CdmBatchItem {
    pub data: *const u8,
    pub data_len: u32,
    pub key_id: *const u8,
    pub key_id_len: u32,
    pub iv: *const u8,
    pub iv_len: u32,
    pub subs: *const u32,
    pub num_subs: u32,
    pub is_cbcs: u32,
    pub crypt_blocks: u32,
    pub skip_blocks: u32,
}
use std::sync::atomic::{AtomicU64, Ordering};

mod error;
pub mod vendor;

pub struct BatchJob<'a> {
    pub data: &'a [u8],
    pub key_id: &'a [u8],
    pub iv: &'a [u8],
    pub subsamples: &'a [(u32, u32)],
    pub is_cbcs: bool,
    pub pattern: (u32, u32),
}

pub use error::{DecryptStatus, Error, KeyStatus, Result};

extern "C" {
    fn ch_open(so_path: *const c_char) -> c_int;
    fn ch_challenge(init_data: *const u8, len: u32, out: *mut *mut u8, out_len: *mut u32) -> c_int;
    fn ch_update(license: *const u8, len: u32) -> c_int;
    fn ch_decrypt(
        data: *const u8,
        data_size: u32,
        key_id: *const u8,
        key_id_size: u32,
        iv: *const u8,
        iv_size: u32,
        subs: *const u32,
        num_subs: u32,
        is_cbcs: u32,
        crypt_blocks: u32,
        skip_blocks: u32,
        out: *mut *mut u8,
        out_len: *mut u32,
    ) -> c_int;
    fn ch_decrypt_batch(
        items: *const CdmBatchItem,
        count: u32,
        out_lens: *mut u32,
        out_bytes: *mut *mut u8,
    ) -> c_int;
    fn ch_usable_key_id_count() -> u32;
    fn ch_usable_key_id_at(index: u32, out: *mut u8, cap: u32) -> c_int;
    fn ch_free(p: *mut u8);
    fn ch_close();
}

/// Copy a shim-allocated buffer into a `Vec` and free it.
///
/// The shim hands back `malloc(0)` for an empty result, which may be null, and
/// `from_raw_parts` requires a non-null pointer even for length 0.
///
/// # Safety
/// `out` must be null or a `len`-byte buffer allocated by the shim that is not
/// used again after this call.
unsafe fn take(out: *mut u8, len: u32) -> Vec<u8> {
    if out.is_null() {
        return Vec::new();
    }
    let v = std::slice::from_raw_parts(out, len as usize).to_vec();
    ch_free(out);
    v
}

/// A handle to the process Widevine CDM.
///
/// The underlying native CDM is a single global instance, so every `CdmHost`
/// drives the same CDM; opening again re-initializes it. Treat it as one
/// process-wide resource rather than many independent objects. Dropping the
/// most recently opened `CdmHost` destroys the CDM and unloads its library;
/// dropping an older one is a no-op.
///
/// The native shim keeps that instance in unsynchronized global state, so the
/// CDM must be driven from a single thread. `CdmHost` is therefore neither
/// `Send` nor `Sync`; keep it on the thread that opened it, and do not open
/// CDMs on more than one thread.
pub struct CdmHost {
    /// Which `open` produced this handle, so dropping a stale one does not
    /// close the CDM a later `open` installed.
    generation: u64,
    _not_sync: PhantomData<*mut ()>,
}

/// Bumped by every `open`; the live CDM belongs to the handle holding the
/// current value.
static GENERATION: AtomicU64 = AtomicU64::new(0);

impl CdmHost {
    /// Load + initialize the CDM at `so_path` (e.g. Brave's `libwidevinecdm.so`).
    /// The path is supplied by the caller — nothing is downloaded or copied.
    pub fn open(so_path: impl AsRef<Path>) -> Result<Self> {
        let path = so_path.as_ref();
        let s = path
            .to_str()
            .ok_or_else(|| Error::NonUtf8Path(path.to_path_buf()))?;
        let c = CString::new(s).map_err(|_| Error::NulInPath(path.to_path_buf()))?;
        let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
        match unsafe { ch_open(c.as_ptr()) } {
            0 => Ok(CdmHost {
                generation,
                _not_sync: PhantomData,
            }),
            n => Err(Error::from_open(n, path.to_path_buf())),
        }
    }

    /// Ensure a CDM exists under `dir`, then [`open`](Self::open) it.
    ///
    /// If `dir/libwidevinecdm.so` is already present it's used as-is. Otherwise it
    /// is installed there by [`vendor::ensure`]: copied from a detected local
    /// Chromium-family CDM (Brave/Chrome/Chromium/Spotify/Discord), or — with the
    /// `download` feature enabled — fetched from the official Google Chrome
    /// package. Lets a host app be self-contained without you redistributing the
    /// proprietary CDM binary.
    pub fn install_or_open(dir: impl AsRef<Path>) -> Result<Self> {
        let so = vendor::ensure(dir.as_ref())?;
        Self::open(so)
    }

    /// Generate a license challenge from a CENC `pssh` box. This is a real
    /// ChromeCDM challenge — the device Widevine services accept.
    pub fn challenge(&self, pssh_box: &[u8]) -> Result<Vec<u8>> {
        let mut out = std::ptr::null_mut();
        let mut len = 0u32;
        match unsafe { ch_challenge(pssh_box.as_ptr(), pssh_box.len() as u32, &mut out, &mut len) }
        {
            0 => Ok(unsafe { take(out, len) }),
            n => Err(Error::from_challenge(n)),
        }
    }

    /// Feed the license response back into the CDM (so it learns the content keys).
    /// Succeeds only once at least one key is usable; otherwise the error names
    /// the status the CDM reported.
    pub fn update(&self, license: &[u8]) -> Result<()> {
        match unsafe { ch_update(license.as_ptr(), license.len() as u32) } {
            0 => Ok(()),
            n => Err(Error::from_update(n)),
        }
    }

    /// Decrypts a batch of samples in parallel inside the CDM worker, preserving order.
    /// Decrypts a whole batch on the CDM's own thread in one FFI call.
    pub fn decrypt_batch(&self, jobs: &[crate::BatchJob]) -> Result<Vec<Vec<u8>>> {
        if jobs.is_empty() {
            return Ok(Vec::new());
        }
        let flat_subs: Vec<Vec<u32>> = jobs.iter().map(|j| {
            let mut v = Vec::with_capacity(j.subsamples.len() * 2);
            for &(c, e) in j.subsamples.iter() { v.push(c); v.push(e); }
            v
        }).collect();
        let items: Vec<CdmBatchItem> = jobs.iter().zip(&flat_subs).map(|(j, subs)| CdmBatchItem {
            data: j.data.as_ptr(),
            data_len: j.data.len() as u32,
            key_id: j.key_id.as_ptr(),
            key_id_len: j.key_id.len() as u32,
            iv: j.iv.as_ptr(),
            iv_len: j.iv.len() as u32,
            subs: subs.as_ptr(),
            num_subs: j.subsamples.len() as u32,
            is_cbcs: u32::from(j.is_cbcs),
            crypt_blocks: j.pattern.0,
            skip_blocks: j.pattern.1,
        }).collect();
        let mut lens = vec![0u32; jobs.len()];
        let mut raw: *mut u8 = std::ptr::null_mut();
        let rc = unsafe { ch_decrypt_batch(items.as_ptr(), items.len() as u32, lens.as_mut_ptr(), &mut raw) };
        if rc != 0 {
            return Err(Error::from_decrypt(rc));
        }
        let mut out = Vec::with_capacity(jobs.len());
        unsafe {
            let mut offset = 0usize;
            for len in &lens {
                let n = *len as usize;
                if n > 0 && !raw.is_null() {
                    out.push(std::slice::from_raw_parts(raw.add(offset), n).to_vec());
                } else {
                    out.push(Vec::new());
                }
                offset += n;
            }
            ch_free(raw);
        }
        Ok(out)
    }

    /// Returns the 16-byte key IDs currently marked usable in the CDM session.
    pub fn usable_key_ids(&self) -> Vec<[u8; 16]> {
        unsafe {
            let count = ch_usable_key_id_count();
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count {
                let mut kid = [0u8; 16];
                if ch_usable_key_id_at(i, kid.as_mut_ptr(), 16) == 0 {
                    out.push(kid);
                }
            }
            out
        }
    }

    /// Decrypt one CENC buffer with the loaded keys (AES-CTR). See [`Self::decrypt_cbcs`].
    pub fn decrypt(
        &self,
        data: &[u8],
        key_id: &[u8],
        iv: &[u8],
        subsamples: &[(u32, u32)],
    ) -> Result<Vec<u8>> {
        self.decrypt_scheme(data, key_id, iv, subsamples, false, (0, 0))
    }

    /// Decrypt one CBCS buffer with the loaded keys and pattern (crypt, skip) block counts.
    pub fn decrypt_cbcs(
        &self,
        data: &[u8],
        key_id: &[u8],
        iv: &[u8],
        subsamples: &[(u32, u32)],
        pattern: (u32, u32),
    ) -> Result<Vec<u8>> {
        self.decrypt_scheme(data, key_id, iv, subsamples, true, pattern)
    }

    fn decrypt_scheme(
        &self,
        data: &[u8],
        key_id: &[u8],
        iv: &[u8],
        subsamples: &[(u32, u32)],
        is_cbcs: bool,
        pattern: (u32, u32),
    ) -> Result<Vec<u8>> {
        let mut subs: Vec<u32> = Vec::with_capacity(subsamples.len() * 2);
        for &(c, e) in subsamples {
            subs.push(c);
            subs.push(e);
        }
        let mut out = std::ptr::null_mut();
        let mut len = 0u32;
        match unsafe {
            ch_decrypt(
                data.as_ptr(),
                data.len() as u32,
                key_id.as_ptr(),
                key_id.len() as u32,
                iv.as_ptr(),
                iv.len() as u32,
                subs.as_ptr(),
                subsamples.len() as u32,
                u32::from(is_cbcs),
                pattern.0,
                pattern.1,
                &mut out,
                &mut len,
            )
        } {
            0 => Ok(unsafe { take(out, len) }),
            n => Err(Error::from_decrypt(n)),
        }
    }
}

impl Drop for CdmHost {
    fn drop(&mut self) {
        if GENERATION.load(Ordering::Relaxed) == self.generation {
            unsafe { ch_close() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_missing_library_fails_to_load() {
        let path = Path::new("/nonexistent/libwidevinecdm.so");
        assert!(matches!(CdmHost::open(path), Err(Error::Load(p)) if p == path));
    }

    #[test]
    fn open_rejects_nul_in_path() {
        assert!(matches!(
            CdmHost::open("/tmp/a\0b"),
            Err(Error::NulInPath(_))
        ));
    }
}
