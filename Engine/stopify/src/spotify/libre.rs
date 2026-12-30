//! librespot, the desktop client's own way in, which zotify asks the same way.
//!
//! The account that signed in to the web player lends librespot its access token, and librespot
//! asks for the song as a player would: the encrypted Ogg Vorbis from its place, and the key of
//! the song as if it were going to play it. The body stays encrypted until it is written down.

use librespot_core::{
    Error as LibreError, FileId, SpotifyId, SpotifyUri,
    authentication::Credentials,
    cdn_url::CdnUrl,
    config::SessionConfig,
    error::ErrorKind,
    session::Session,
};
use librespot_metadata::{Metadata as _, audio::file::AudioFileFormat as Format, audio::file::AudioFiles, Track as Recording};
use std::collections::HashSet;

use super::Spotify;
use crate::models::Track;
use crate::service::Quality;
use crate::{Error, Result};

/// The Ogg Vorbis that Spotify keeps of every song, the most first. 320 is of Premium.
const VORBIS: [Format; 3] = [Format::OGG_VORBIS_320, Format::OGG_VORBIS_160, Format::OGG_VORBIS_96];

/// The files of a song to try, the best first. 320 is of Premium, and FLAC is asked for and not
/// given yet: what follows is what every song has today. The little one is always the last resort.
fn wanted(files: &AudioFiles, most: Quality, premium: bool) -> Vec<FileId> {
    let vorbis = |first: usize| VORBIS[first..].to_vec();
    let mut names = match most {
        // The least there is, and what is left if the song does not have it.
        Quality::Standard => vorbis(2).into_iter().chain(vorbis(1)).collect(),
        Quality::High => vorbis(usize::from(!premium)),
        Quality::Lossless => {
            let mut names = vorbis(usize::from(!premium));
            if premium {
                names.insert(0, Format::FLAC_FLAC);
            }
            names
        }
    };
    names.push(Format::OGG_VORBIS_96);
    // Each one once, in their order.
    let mut seen = HashSet::new();
    names.into_iter().filter(|format| seen.insert(*format)).filter_map(|format| files.get(&format).copied()).collect()
}

/// What a download of Spotify's starts with.
pub(crate) struct Encrypted {
    /// The body, still encrypted.
    pub answer: reqwest::Response,
    /// The key of the song, asked for as a player asks.
    pub key: [u8; 16],
    /// Its place in the album, and the year the album came out.
    pub track_number: u32,
    pub disc_number: u32,
    pub year: u32,
}

/// librespot's own session, made of the access token that the web player has.
pub(crate) struct Libre {
    /// The token that it was made of. Another one means another session.
    made: String,
    session: Session,
}

impl Spotify {
    /// librespot's session of this account, kept while the token is the same.
    async fn libre(&self) -> Result<Session> {
        let token = self.session().await?.access.clone();
        let mut slot = self.librespot.lock().await;
        if let Some(libre) = slot.as_ref()
            && libre.made == token
            && !libre.session.is_invalid()
        {
            return Ok(libre.session.clone());
        }
        let config = SessionConfig { device_id: self.store.read(|saved| saved.spotify_device.clone()), ..SessionConfig::default() };
        let session = Session::new(config, None);
        // The token says whose account this is; Spotify answers with what lasts longer, and
        // librespot keeps that to itself for the next connection.
        if let Err(error) = session.connect(Credentials::with_access_token(&token), false).await {
            log::warn!("Spotify's downloads could not enter: {error}");
            return Err(match error.kind {
                ErrorKind::PermissionDenied | ErrorKind::Unauthenticated => {
                    Error::Auth("Sign in to Spotify to download its songs".into())
                }
                error => Error::Network(error.to_string()),
            });
        }
        *slot = Some(Libre { made: token, session: session.clone() });
        Ok(session)
    }

    /// The encrypted body of a song, its key and what its tags say.
    pub(crate) async fn download(&self, song: &Track, most: Quality) -> Result<Encrypted> {
        let session = self.libre().await?;
        let uri = SpotifyUri::from_uri(&format!("spotify:track:{}", song.id))?;
        let recording = match Recording::get(&session, &uri).await {
            Ok(recording) => recording,
            Err(error) if absent(&error) => return Err(Error::Data(NO_AUDIO.into())),
            Err(error) => return Err(stopped(error)),
        };
        let premium = self.premium().await;
        let id = SpotifyId::from_base62(&song.id)?;
        for file in wanted(&recording.files, most, premium) {
            // The key first, as a player asks it, and only then the body it opens.
            let key = match session.audio_key().request(id, file).await {
                Ok(key) => key,
                Err(error) if absent(&error) => continue,
                Err(error) => return Err(stopped(error)),
            };
            let cdn = match CdnUrl::new(file).resolve_audio(&session).await {
                Ok(cdn) => cdn,
                Err(error) if absent(&error) => continue,
                Err(error) => return Err(stopped(error)),
            };
            let urls = match cdn.try_get_urls() {
                Ok(urls) => urls,
                Err(error) if absent(&error) => continue,
                Err(error) => return Err(stopped(error)),
            };
            for url in urls {
                let answer = match self.http.get(url).send().await {
                    Ok(answer) => answer,
                    Err(error) => return Err(error.into()),
                };
                if answer.status().is_success() {
                    let year = recording.album.date.year().max(0) as u32;
                    return Ok(Encrypted {
                        answer,
                        key: key.0,
                        track_number: recording.number.max(0) as u32,
                        disc_number: recording.disc_number.max(0) as u32,
                        year,
                    });
                }
                // Another address of the same file can still have it. A limit or a failure of the
                // service stops the batch instead of asking for the next song.
                let status = answer.status().as_u16();
                if !matches!(status, 404 | 410) {
                    return Err(Error::Http { status, body: String::new() });
                }
            }
        }
        Err(Error::Data(NO_AUDIO.into()))
    }
}

const NO_AUDIO: &str = "Spotify has no audio of this song here";

/// The file is not there. librespot also says Unavailable when the service answers 503, and that one names the status.
fn absent(error: &LibreError) -> bool {
    match error.kind {
        ErrorKind::NotFound => true,
        ErrorKind::Unavailable => !error.to_string().contains("status code"),
        _ => false,
    }
}

/// A limit, a timeout or a refusal of the session. The batch stops, instead of trying the next song.
fn stopped(error: LibreError) -> Error {
    match error.kind {
        ErrorKind::PermissionDenied | ErrorKind::Unauthenticated => {
            Error::Auth("Sign in to Spotify to download its songs".into())
        }
        ErrorKind::NotFound => Error::Data(NO_AUDIO.into()),
        _ => Error::Network(error.to_string()),
    }
}

impl From<LibreError> for Error {
    /// What librespot says, as ours says it.
    fn from(error: LibreError) -> Self {
        match error.kind {
            ErrorKind::PermissionDenied | ErrorKind::Unauthenticated => {
                Error::Auth("Sign in to Spotify to download its songs".into())
            }
            error => Error::Data(error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(formats: &[Format]) -> AudioFiles {
        AudioFiles(formats.iter().copied().zip(std::iter::repeat_n(FileId([7; 20]), formats.len())).collect())
    }

    #[test]
    fn the_ladder_goes_down_to_what_the_account_and_the_song_have() {
        let every = files(&VORBIS);
        let ask = |most, premium| wanted(&every, most, premium).len();
        // 320 with Premium, 160 without it. FLAC is not given out yet, so it is not counted here.
        assert_eq!(ask(Quality::High, true), 3);
        assert_eq!(ask(Quality::High, false), 2);
        assert_eq!(ask(Quality::Lossless, true), 3);
        assert_eq!(ask(Quality::Standard, false), 2);

        // The little one stays, whoever asked.
        let some = |wanted: Vec<FileId>| wanted == vec![FileId([7; 20]); wanted.len()];
        assert!(some(wanted(&every, Quality::High, true)));
        assert!(some(wanted(&every, Quality::Standard, false)));

        // A song can miss a file. The ones that it has, in their order, are the ones that are asked.
        let mut without_160 = every.clone();
        without_160.0.remove(&Format::OGG_VORBIS_160);
        assert_eq!(wanted(&without_160, Quality::High, false).len(), 1);

        // FLAC first where it was asked for, before the Vorbis that is given.
        let mut flac = every.clone();
        flac.0.insert(Format::FLAC_FLAC, FileId([3; 20]));
        let lossless = wanted(&flac, Quality::Lossless, true);
        assert_eq!(lossless[0], FileId([3; 20]));
        assert_eq!(wanted(&flac, Quality::Lossless, false).first(), Some(&FileId([7; 20])));
    }

    #[test]
    fn a_missing_file_is_skipped_and_a_limit_or_a_cut_stops_the_batch() {
        let missing = LibreError::unavailable("audio key error");
        let storage = LibreError::unavailable("resolved storage is not for CDN");
        let down = LibreError::unavailable("Response status code: 503");
        let limited = LibreError::resource_exhausted("rate limited for at least another 10 seconds");
        assert!(absent(&missing) && absent(&storage) && absent(&LibreError::not_found("no such track")));
        assert!(!absent(&down) && !absent(&limited) && !absent(&LibreError::aborted("audio key response timeout")));
        assert!(matches!(stopped(limited), Error::Network(_)));
        assert!(matches!(stopped(down), Error::Network(_)));
        assert!(matches!(stopped(LibreError::unauthenticated("")), Error::Auth(_)));
    }
}

