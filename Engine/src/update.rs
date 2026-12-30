//! Later versions of the app, from its releases on GitHub.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::{fs, io};

use aws_lc_rs::digest;
use reqwest::Client;
use serde_json::Value;
use surco_core::{Error, Result};

/// What GitHub's API says of the latest release, which release.yml leaves in it. The API itself answers only 60 times
/// an hour to everyone behind one address, and then 403.
const LATEST: &str = "https://github.com/Niiihuel/surco/releases/latest/download/latest.json";

/// What each system downloads. The Surco before this one named its files otherwise, so none of its versions is taken
/// for a later one of this.
pub const PACKAGE: &str = if cfg!(all(target_os = "android", target_arch = "arm")) {
    "Surco-android-arm32.apk"
} else if cfg!(target_os = "android") {
    "Surco-android-arm64.apk"
} else if cfg!(target_os = "windows") {
    "Surco-windows-x86_64.zip"
} else if cfg!(target_os = "macos") {
    "Surco-macos-arm64.tar.gz"
} else {
    "Surco-linux-x86_64.tar.gz"
};
/// What opens, in that package.
const PROGRAM: &str = if cfg!(target_os = "windows") {
    "surco.exe"
} else if cfg!(target_os = "macos") {
    "Surco.app"
} else {
    "surco"
};
const MOST: usize = 512 << 20;

/// Beside the app, so that they are only moved: what comes, and what was there before it.
const FRESH: &str = ".surco-new";
const OLD: &str = ".surco-old";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// Where a person reads about it.
    pub page: String,
    pub notes: String,
    package: String,
    sha256: String,
}

/// The latest version, if it is later than this one and is made for this system.
pub async fn check(http: &Client, own: &str) -> Result<Option<Release>> {
    if let Some(root) = root() {
        // From the last time. It cannot go while that one still closes, and then the next one takes it.
        let _ = fs::remove_dir_all(root.join(OLD));
    }
    // MUSIC_UPDATES asks somewhere else, to try it.
    let address = std::env::var("MUSIC_UPDATES").unwrap_or_else(|_| LATEST.into());
    let answer = http.get(address).header("User-Agent", "Surco").send().await?;
    // None is published.
    if answer.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let answer = answer.error_for_status()?;
    Ok(later(&answer.json().await?, own))
}

fn later(release: &Value, own: &str) -> Option<Release> {
    let version = release["tag_name"].as_str()?.trim_start_matches('v');
    if parts(version)? <= parts(own)? {
        return None;
    }
    let package = release["assets"].as_array()?.iter().find(|file| file["name"] == PACKAGE)?;
    Some(Release {
        version: version.into(),
        page: release["html_url"].as_str()?.into(),
        notes: release["body"].as_str().unwrap_or_default().replace('\r', "").trim().into(),
        package: package["browser_download_url"].as_str()?.into(),
        sha256: package["digest"].as_str()?.strip_prefix("sha256:")?.into(),
    })
}

fn parts(version: &str) -> Option<[u64; 3]> {
    let parts = version.split('.').map(|part| part.parse().ok()).collect::<Option<Vec<_>>>()?;
    parts.try_into().ok()
}

/// Puts the release where this app is, and gives what to open. `progress` goes from 0 to 1. On Android it only leaves
/// the package in `data`, for the system to install it.
pub async fn install(http: &Client, release: &Release, data: &Path, progress: impl Fn(f32)) -> Result<PathBuf> {
    if cfg!(target_os = "android") {
        let package = data.join(PACKAGE);
        fs::write(&package, download(http, release, progress).await?)?;
        return Ok(package);
    }
    let root = root().ok_or_else(|| Error::Data("Surco cannot tell where it is installed".into()))?;
    // Before the download, which would be for nothing.
    let refused = |error: io::Error| Error::Data(format!("Surco cannot be replaced where it is ({error})"));
    let fresh = root.join(FRESH);
    let _ = fs::remove_dir_all(&fresh);
    fs::create_dir(&fresh).map_err(refused)?;
    let result = async {
        let bytes = download(http, release, progress).await?;
        let (root, fresh) = (root, fresh.clone());
        let placed = tokio::task::spawn_blocking(move || place(&bytes, &fresh, &root)).await;
        placed.map_err(|error| Error::Data(error.to_string()))?.map_err(refused)
    }
    .await;
    let _ = fs::remove_dir_all(&fresh);
    result.map(|()| root.join(PROGRAM))
}

async fn download(http: &Client, release: &Release, progress: impl Fn(f32)) -> Result<Vec<u8>> {
    let mut answer = http.get(&release.package).header("User-Agent", "Surco").send().await?.error_for_status()?;
    let whole = answer.content_length().filter(|whole| *whole > 0);
    let mut bytes = Vec::new();
    let mut told = 0;
    while let Some(chunk) = answer.chunk().await? {
        if bytes.len() + chunk.len() > MOST {
            return Err(Error::Data("the update is too large".into()));
        }
        bytes.extend_from_slice(&chunk);
        // Once for each hundredth, and not for each piece.
        let now = whole.map_or(0, |whole| bytes.len() as u64 * 100 / whole);
        if now > told {
            told = now;
            progress(now as f32 / 100.0);
        }
    }
    if sha256(&bytes) != release.sha256.to_lowercase() {
        return Err(Error::Data("the update did not arrive whole".into()));
    }
    Ok(bytes)
}

fn sha256(bytes: &[u8]) -> String {
    digest::digest(&digest::SHA256, bytes).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The directory that has the app. It is asked before the first update, which moves the program that runs.
fn root() -> Option<&'static Path> {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    let find = || {
        // What runs there is the system's, which installs what is downloaded.
        if cfg!(target_os = "android") {
            return None;
        }
        let program = std::env::current_exe().ok()?.canonicalize().ok()?;
        // Surco.app/Contents/MacOS/Surco
        let app = program.ancestors().nth(if cfg!(target_os = "macos") { 3 } else { 0 })?;
        Some(app.parent()?.to_owned())
    };
    ROOT.get_or_init(find).as_deref()
}

fn place(package: &[u8], fresh: &Path, root: &Path) -> io::Result<()> {
    let file = fresh.join("package");
    fs::write(&file, package)?;
    // Every system has one, and that of Windows opens a .zip too.
    let tar = std::env::var_os("SystemRoot").map_or("tar".into(), |root| Path::new(&root).join("System32/tar.exe"));
    let mut unpack = Command::new(tar);
    // Without the window of a console.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut unpack, 0x0800_0000);
    let done = unpack.arg("-xf").arg(&file).arg("-C").arg(fresh).status()?;
    fs::remove_file(&file)?;
    if !done.success() || !fresh.join(PROGRAM).exists() {
        return Err(io::Error::other("the update has no app"));
    }
    swap(fresh, root)
}

/// Puts each thing of `fresh` in the place of the one with its name. A program that runs can be moved but, in
/// Windows, not written over.
fn swap(fresh: &Path, root: &Path) -> io::Result<()> {
    let old = root.join(OLD);
    let _ = fs::remove_dir_all(&old);
    fs::create_dir_all(&old)?;
    let names = fs::read_dir(fresh)?.map(|entry| Ok(entry?.file_name())).collect::<io::Result<Vec<_>>>()?;
    for (at, name) in names.iter().enumerate() {
        let (place, before) = (root.join(name), old.join(name));
        let moved = if place.exists() { fs::rename(&place, &before) } else { Ok(()) };
        if let Err(error) = moved.and_then(|()| fs::rename(fresh.join(name), &place)) {
            // As it was.
            for (each, name) in names[..=at].iter().enumerate() {
                if each < at {
                    let _ = fs::rename(root.join(name), fresh.join(name));
                }
                if old.join(name).exists() {
                    let _ = fs::rename(old.join(name), root.join(name));
                }
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, file: &str) -> Value {
        json!({
            "tag_name": tag, "html_url": "https://page", "body": "New\r\nthings\r\n",
            "assets": [{ "name": file, "browser_download_url": "https://file", "digest": "sha256:ab" }]
        })
    }

    #[test]
    fn only_a_later_version_for_this_system_is_offered() {
        let found = later(&release("v0.0.10", PACKAGE), "0.0.9").unwrap();
        assert_eq!((found.version.as_str(), found.notes.as_str()), ("0.0.10", "New\nthings"));
        assert_eq!(later(&release("v0.0.9", PACKAGE), "0.0.9"), None);
        assert_eq!(later(&release("v0.0.8", PACKAGE), "0.0.9"), None);
        // The app that had the name before.
        assert_eq!(later(&release("v1.1.1", "surco-1.1.1-linux-x86_64.tar.gz"), "0.0.1"), None);
        assert_eq!(later(&json!({ "message": "Not Found" }), "0.0.1"), None);
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("surco-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join(FRESH)).unwrap();
        // As `root` gives it, which in Windows is not how it is usually written.
        folder.canonicalize().unwrap()
    }

    #[test]
    fn the_app_is_replaced_and_what_is_beside_it_stays() {
        let root = folder("replaced");
        let made = root.join("made");
        fs::create_dir_all(made.join("resources")).unwrap();
        fs::write(made.join(PROGRAM), "new").unwrap();
        fs::write(made.join("resources/one"), "new").unwrap();
        let package = root.join("package.tar");
        let tar = Command::new("tar").arg("-cf").arg(&package).arg("-C").arg(&made).args([PROGRAM, "resources"]).status();
        assert!(tar.unwrap().success());
        fs::write(root.join(PROGRAM), "old").unwrap();
        fs::write(root.join("mine"), "mine").unwrap();

        place(&fs::read(&package).unwrap(), &root.join(FRESH), &root).unwrap();
        let read = |name: &str| fs::read_to_string(root.join(name)).unwrap();
        assert_eq!([read(PROGRAM), read("resources/one"), read("mine")], ["new", "new", "mine"]);
        assert_eq!(fs::read_to_string(root.join(OLD).join(PROGRAM)).unwrap(), "old");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_package_that_cannot_be_opened_changes_nothing() {
        let root = folder("broken");
        fs::write(root.join(PROGRAM), "old").unwrap();
        assert!(place(b"not a package", &root.join(FRESH), &root).is_err());
        assert_eq!(fs::read_to_string(root.join(PROGRAM)).unwrap(), "old");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_file_is_known_by_its_sum() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
