//! What belongs to the account: its library, favourites, playlists and history.

use std::collections::{HashMap, HashSet};

use base64::{Engine as _, prelude::BASE64_STANDARD as STANDARD};
use serde_json::{Value, json};

use crate::models::{Item, Kind, LibraryEntry, Profile, Track};
use crate::parse::{self, list, text};
use crate::{Engine, Error, Result, now_ms, youtube};

const PLAYLISTS: &str = "https://spclient.wg.spotify.com/playlist/v2";
const PERMISSIONS: &str = "https://spclient.wg.spotify.com/playlist-permission/v1/playlist";
/// How long an invitation to add songs works, as in Spotify's own.
const INVITED_MS: u64 = 7 * 24 * 60 * 60 * 1000;
const HISTORY: usize = 100;

/// The rows of a page of the library. An answer without them is a failure, and not an empty library.
fn rows<'a>(answer: &'a Value, page: &'a Value) -> Result<&'a [Value]> {
    page["items"].as_array().map(Vec::as_slice).ok_or_else(|| {
        let reason = answer["errors"][0]["message"].as_str().unwrap_or("Spotify did not send the library");
        Error::Data(reason.to_owned())
    })
}

impl Engine {
    /// Who is signed in. The last answer is kept for when there is no network.
    pub async fn profile(&self) -> Result<Profile> {
        let value = match self.query("profileAttributes", json!({})).await {
            Err(Error::Network(text)) => return self.store.read(|saved| saved.profile.clone()).ok_or(Error::Network(text)),
            value => value?,
        };
        let data = &value["data"]["me"]["profile"];
        let id = text(&data["username"]).or_else(|| text(&data["uri"]).map(|uri| parse::id(&uri).to_owned())).ok_or_else(|| Error::Auth("no account in this session".into()))?;
        let profile = Profile { name: text(&data["name"]).unwrap_or_else(|| id.clone()), avatar_url: parse::image(&data["avatar"]["sources"]), id };
        self.store.update(|saved| saved.profile = Some(profile.clone()))?;
        Ok(profile)
    }

    /// Playlists, folders, albums, artists, podcasts and audiobooks, as "Your Library" lists them.
    pub async fn library(&self) -> Result<Vec<LibraryEntry>> {
        let (mut entries, mut read): (Vec<LibraryEntry>, usize) = (Vec::new(), 0);
        loop {
            let value = self
                .query(
                    "libraryV3",
                    json!({ "filters": [], "order": null, "textFilter": "", "features": ["LIKED_SONGS", "YOUR_EPISODES_V2", "PRERELEASES", "EVENTS"],
                        "limit": 100, "offset": read, "flatten": true, "expandedFolders": [], "folderUri": null, "includeFoldersWhenFlattening": true }),
                )
                .await?;
            let page = &value["data"]["me"]["libraryV3"];
            let rows = rows(&value, page)?;
            read += rows.len();
            entries.extend(rows.iter().filter_map(parse::library_entry));
            if rows.is_empty() || read >= page["totalCount"].as_u64().unwrap_or(0) as usize {
                let mut seen = HashSet::new();
                entries.retain(|entry| seen.insert(entry.item.uri.clone()));
                return Ok(entries);
            }
        }
    }

    /// Every liked song, newest first.
    pub async fn liked(&self) -> Result<Vec<Track>> {
        let (mut tracks, mut read) = (Vec::new(), 0);
        loop {
            let value = self.query("fetchLibraryTracks", json!({ "offset": read, "limit": 50 })).await?;
            let page = &value["data"]["me"]["library"]["tracks"];
            let rows = rows(&value, page)?;
            read += rows.len();
            tracks.extend(rows.iter().filter_map(|row| {
                // The address is on the wrapper, beside the data.
                let mut data = row["track"]["data"].clone();
                if data["uri"].is_null() {
                    data.as_object_mut()?.insert("uri".into(), row["track"]["_uri"].clone());
                }
                parse::track(&data)
            }));
            if rows.is_empty() || read >= page["totalCount"].as_u64().unwrap_or(0) as usize {
                break;
            }
        }
        self.store.update(|saved| saved.favorites = tracks.iter().map(|track: &Track| track.id.clone()).collect())?;
        Ok(tracks)
    }

    /// Whether a song is liked, by the last this device knows.
    pub fn is_favorite(&self, uri: &str) -> bool {
        self.store.read(|saved| match youtube::owns(uri) {
            true => saved.device.liked.iter().any(|track| track.uri == uri),
            false => saved.favorites.contains(parse::id(uri)),
        })
    }

    /// Likes a song or takes the like back. This device only remembers it once Spotify has.
    pub async fn set_favorite(&self, track: &Track, on: bool) -> Result<()> {
        if youtube::owns(&track.uri) {
            return Ok(self.store.update(|saved| saved.device.like(track, on))?);
        }
        self.save(&track.uri, on).await?;
        self.store.update(|saved| if on { saved.favorites.insert(track.id.clone()) } else { saved.favorites.remove(&track.id) })?;
        Ok(())
    }

    /// Puts an album, a playlist, an artist or a podcast in the library, or takes it out.
    pub async fn save(&self, uri: &str, on: bool) -> Result<()> {
        let operation = if on { "addToLibrary" } else { "removeFromLibrary" };
        self.mutate(operation, json!({ "libraryItemUris": [uri], "interactionId": null })).await
    }

    /// Whether each address is in the library, asked to Spotify.
    pub async fn in_library(&self, uris: &[String]) -> Result<Vec<bool>> {
        let value = self.query("areEntitiesInLibrary", json!({ "uris": uris })).await?;
        Ok(list(&value["data"]["lookup"]).iter().map(|entry| entry["data"]["saved"].as_bool().unwrap_or(false)).collect())
    }

    /// Asks whether a song is liked, so that [`Engine::is_favorite`] is right about it.
    pub async fn check_favorite(&self, track: &Track) -> Result<()> {
        let on = self.in_library(std::slice::from_ref(&track.uri)).await?.first().copied().unwrap_or(false);
        if on != self.is_favorite(&track.uri) {
            self.store.update(|saved| if on { saved.favorites.insert(track.id.clone()) } else { saved.favorites.remove(&track.id) })?;
        }
        Ok(())
    }

    /// Makes a playlist and puts it first in the library. Gives its address.
    pub async fn create_playlist(&self, name: &str, description: &str, public: bool) -> Result<String> {
        let user = self.profile().await?.id;
        let mut values = json!({ "name": name });
        if !description.is_empty() {
            values["description"] = description.into();
        }
        let body = json!({ "ops": [{ "kind": "UPDATE_LIST_ATTRIBUTES", "updateListAttributes": { "newAttributes": { "values": values } } }] });
        let made: Value = self.send(|http| http.post(format!("{PLAYLISTS}/playlist")).header("Accept", "application/json").json(&body)).await?.json().await?;
        let uri = text(&made["uri"]).ok_or_else(|| Error::Data("Spotify gave no playlist address".into()))?;
        let add = json!({ "deltas": [{ "ops": [{ "kind": "ADD", "add": { "addFirst": true, "items": [
            { "uri": uri, "attributes": { "timestamp": now_ms().to_string(), "public": public } }] } }], "info": { "source": { "client": "WEBPLAYER" } } }] });
        self.send(|http| http.post(format!("{PLAYLISTS}/user/{user}/rootlist/changes")).header("Accept", "application/json").json(&add)).await?;
        Ok(uri)
    }

    /// Gives one's own playlist another picture, a JPEG. Gives the picture's address.
    pub async fn set_cover(&self, playlist: &str, jpeg: &[u8]) -> Result<String> {
        let list = format!("{PLAYLISTS}/playlist/{}", parse::id(playlist));
        let upload = |http: &reqwest::Client| http.post("https://image-upload.spotify.com/v4/playlist").header("Content-Type", "image/jpeg").body(jpeg.to_vec());
        let sent: Value = self.send(upload).await?.json().await?;
        let token = text(&sent["uploadToken"]).ok_or_else(|| Error::Data("Spotify did not take the picture".into()))?;
        let register = json!({ "uploadToken": token });
        let known: Value = self.send(|http| http.post(format!("{list}/register-image")).header("Accept", "application/json").json(&register)).await?.json().await?;
        let picture = text(&known["picture"]).ok_or_else(|| Error::Data("Spotify gave the picture no name".into()))?;
        self.change_playlist(playlist, json!({ "picture": picture, "formatAttributes": [], "pictureSize": [] })).await?;
        picture_url(&picture).ok_or_else(|| Error::Data("Spotify gave the picture a wrong name".into()))
    }

    /// Gives one's own playlist another name and description.
    pub async fn rename_playlist(&self, playlist: &str, name: &str, description: &str) -> Result<()> {
        self.change_playlist(playlist, json!({ "name": name, "description": description })).await
    }

    async fn change_playlist(&self, playlist: &str, values: Value) -> Result<()> {
        let list = format!("{PLAYLISTS}/playlist/{}", parse::id(playlist));
        let change = json!({ "deltas": [{ "ops": [{ "kind": "UPDATE_LIST_ATTRIBUTES", "updateListAttributes": { "newAttributes": {
            "values": values, "noValue": [] } } }], "info": { "source": { "client": "WEBPLAYER" } } }] });
        self.send(|http| http.post(format!("{list}/changes")).header("Accept", "application/json").json(&change)).await.map(drop)
    }

    /// A link with which others can add songs to one's own playlist, for a week.
    pub async fn invite(&self, playlist: &str) -> Result<String> {
        let id = parse::id(playlist);
        let body = json!({ "permission": { "permissionLevel": "CONTRIBUTOR" }, "ttlMs": INVITED_MS });
        let grant: Value = self.send(|http| http.post(format!("{PERMISSIONS}/{id}/permission-grant")).header("Accept", "application/json").json(&body)).await?.json().await?;
        let token = text(&grant["token"]).ok_or_else(|| Error::Data("Spotify gave no invitation".into()))?;
        let link = reqwest::Url::parse_with_params(&format!("https://open.spotify.com/playlist/{id}"), [("pt", token)]);
        link.map(String::from).map_err(|_| Error::Data("the playlist's address is wrong".into()))
    }

    /// A link for a Blend: once somebody opens it, Spotify makes a playlist of what both listen to.
    pub async fn invite_to_blend(&self) -> Result<String> {
        let url = "https://spclient.wg.spotify.com/blend-invitation/v1/generate";
        let made: Value = self.send(|http| http.post(url).header("Accept", "application/json").header("Content-Length", "0")).await?.json().await?;
        text(&made["invite"]).filter(|link| link.starts_with("https://")).ok_or_else(|| Error::Data("Spotify gave no invitation".into()))
    }

    pub async fn add_to_playlist(&self, playlist: &str, tracks: &[String]) -> Result<()> {
        self.mutate(
            "addToPlaylist",
            json!({ "playlistItemUris": tracks, "playlistUri": playlist, "newPosition": { "moveType": "BOTTOM_OF_PLAYLIST", "fromUid": null }, "interactionId": null }),
        )
        .await
    }

    /// Takes a song out of a playlist, every time it is in it.
    pub async fn remove_from_playlist(&self, playlist: &str, track: &str) -> Result<()> {
        let uids = self.playlist_uids(playlist, track).await?;
        if uids.is_empty() {
            return Ok(());
        }
        self.mutate("removeFromPlaylist", json!({ "playlistUri": playlist, "uids": uids })).await
    }

    /// Takes a playlist out of the library, which is how Spotify deletes one's own.
    pub async fn delete_playlist(&self, playlist: &str) -> Result<()> {
        let url = format!("https://api.spotify.com/v1/playlists/{}/followers", parse::id(playlist));
        self.send(|http| http.delete(&url)).await.map(drop)
    }

    /// What was played, newest first: this device's plays and Spotify's list of every device's.
    pub async fn sync_history(&self) -> Result<Vec<Track>> {
        let value = self.query("recents", json!({ "uris": ["spotify:list:recents:page"], "offset": 0, "limit": 100 })).await?;
        let mut remote: Vec<Track> = list(&value["data"]["lists"][0]["items"]["items"])
            .iter()
            .filter_map(|row| {
                let Item { kind: Kind::Track, track: Some(mut track), .. } = parse::trait_item(&row["entity"])? else { return None };
                track.played_at = parse::millis(&row["playedAt"]["isoString"]).max(parse::millis(&row["addedAt"]["isoString"]));
                Some(track)
            })
            .collect();
        // That list may not say when; the public API does for the last fifty. Days are only a nicety.
        if remote.iter().any(|track| track.played_at == 0)
            && let Ok(answer) = self.send(|http| http.get("https://api.spotify.com/v1/me/player/recently-played?limit=50")).await
            && let Ok(answer) = answer.json::<Value>().await
        {
            let mut times = HashMap::new();
            for row in list(&answer["items"]) {
                times.entry(row["track"]["uri"].as_str().unwrap_or_default()).or_insert_with(|| parse::millis(&row["played_at"]));
            }
            for track in remote.iter_mut().filter(|track| track.played_at == 0) {
                track.played_at = times.get(track.uri.as_str()).copied().unwrap_or(0);
            }
        }
        Ok(self.store.update(|saved| {
            saved.history = merge(&saved.history, &remote);
            saved.history.clone()
        })?)
    }

    /// Of where music comes from.
    pub fn history(&self) -> Vec<Track> {
        self.store.read(|saved| if saved.device.youtube { saved.device.history.clone() } else { saved.history.clone() })
    }

    pub(crate) fn record_play(&self, track: &Track) -> Result<()> {
        let track = Track { played_at: now_ms(), ..track.clone() };
        self.store.update(|saved| {
            if youtube::owns(&track.uri) {
                return saved.device.heard(track);
            }
            saved.history.retain(|played| played.uri != track.uri);
            saved.history.insert(0, track);
            saved.history.truncate(HISTORY);
        })?;
        Ok(())
    }
}

/// Where the picture that Spotify names in base64 is.
fn picture_url(picture: &str) -> Option<String> {
    let bytes = STANDARD.decode(picture).ok().filter(|bytes| !bytes.is_empty())?;
    Some(bytes.iter().fold("https://i.scdn.co/image/".to_owned(), |url, byte| format!("{url}{byte:02x}")))
}

/// This device's plays stay in front while Spotify does not know them yet; then its order rules.
fn merge(local: &[Track], remote: &[Track]) -> Vec<Track> {
    let known: HashSet<&str> = remote.iter().map(|track| track.uri.as_str()).collect();
    let newer = local.iter().take_while(|track| !known.contains(track.uri.as_str()));
    let mut seen = HashSet::new();
    newer.chain(remote).chain(local).filter(|track| seen.insert(track.uri.as_str())).take(HISTORY).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_named_in_hexadecimal() {
        assert_eq!(picture_url("q2cGwAAA").as_deref(), Some("https://i.scdn.co/image/ab6706c00000"));
        assert_eq!((picture_url(""), picture_url("?")), (None, None));
    }

    #[test]
    fn a_library_that_did_not_come_is_not_an_empty_one() {
        let empty = json!({ "items": [] });
        assert_eq!(rows(&json!({}), &empty).unwrap().len(), 0);
        let refused = json!({ "data": { "me": null }, "errors": [{ "message": "not now" }] });
        assert_eq!(rows(&refused, &refused["data"]["me"]["libraryV3"]).unwrap_err().to_string(), "not now");
    }

    #[test]
    fn history_keeps_new_local_plays_first_and_repeats_nothing() {
        let list = |ids: &str| ids.chars().map(|id| Track { uri: id.to_string(), ..Track::default() }).collect::<Vec<_>>();
        let order = |local, remote| merge(&list(local), &list(remote)).iter().map(|track| track.uri.clone()).collect::<String>();
        assert_eq!(order("xab", "bac"), "xbac");
        assert_eq!(order("ab", ""), "ab");
        assert_eq!(order("", "ab"), "ab");
        assert_eq!(order("ay", "ba"), "bay");
    }
}
