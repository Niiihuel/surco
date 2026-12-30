//! What belongs to the account: its library, playlists and history.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

use super::{SCHEME, SPCLIENT, Spotify, parse};
use crate::models::{LibraryEntry, Profile, Track};
use crate::parse::{id, list, text};
use crate::service::Service;
use crate::{Error, Result, now_ms};

/// The rows of a page of the library. An answer without them is a failure, and not an empty library.
fn rows<'a>(answer: &'a Value, page: &'a Value) -> Result<&'a [Value]> {
    page["items"].as_array().map(Vec::as_slice).ok_or_else(|| {
        let reason = answer["errors"][0]["message"].as_str().unwrap_or("Spotify did not send the library");
        Error::Data(reason.to_owned())
    })
}

impl Spotify {
    /// Whose session it is.
    pub(super) async fn who(&self) -> Result<Profile> {
        let value = self.query("profileAttributes", json!({})).await?;
        let data = &value["data"]["me"]["profile"];
        let id = text(&data["username"]).or_else(|| text(&data["uri"]).map(|uri| id(&uri).to_owned()));
        let id = id.ok_or_else(|| Error::Auth("Sign in to see your library".into()))?;
        Ok(Profile { name: text(&data["name"]).unwrap_or_else(|| id.clone()), avatar_url: parse::image(&data["avatar"]["sources"]), id })
    }

    pub async fn profile(&self) -> Result<Profile> {
        self.signed()?;
        match self.who().await {
            Err(Error::Network(text)) => self.account(Service::Spotify, |account| account.profile.clone()).ok_or(Error::Network(text)),
            profile => {
                let profile = profile?;
                self.know(Service::Spotify, profile.clone())?;
                Ok(profile)
            }
        }
    }

    pub async fn library(&self) -> Result<Vec<LibraryEntry>> {
        self.signed()?;
        let (mut entries, mut read): (Vec<LibraryEntry>, usize) = (Vec::new(), 0);
        loop {
            // What is in a folder comes as if it was not.
            let ask = json!({ "filters": [], "order": null, "textFilter": "", "features": ["LIKED_SONGS", "YOUR_EPISODES_V2", "PRERELEASES", "EVENTS"],
                "limit": 100, "offset": read, "flatten": true, "expandedFolders": [], "folderUri": null, "includeFoldersWhenFlattening": false });
            let value = self.query("libraryV3", ask).await?;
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

    pub async fn liked(&self) -> Result<Vec<Track>> {
        self.signed()?;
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
        self.change(Service::Spotify, |account| account.favorites = tracks.iter().map(|track: &Track| track.id.clone()).collect())?;
        Ok(tracks)
    }

    pub async fn save(&self, uri: &str, on: bool) -> Result<()> {
        let operation = if on { "addToLibrary" } else { "removeFromLibrary" };
        self.mutate(operation, json!({ "libraryItemUris": [uri], "interactionId": null })).await
    }

    async fn change_list(&self, path: &str, body: &Value) -> Result<Value> {
        self.signed()?;
        let answer = self.send(|http| http.post(format!("{SPCLIENT}/playlist/v2/{path}")).header("Accept", "application/json").json(body)).await?;
        Ok(answer.json().await.unwrap_or_default())
    }

    /// Makes a playlist and puts it first in the library. Gives its address.
    pub async fn create_playlist(&self, name: &str, description: &str, public: bool) -> Result<String> {
        let user = self.profile().await?.id;
        let values = json!({ "name": name, "description": description });
        let made = self.change_list("playlist", &json!({ "ops": [attributes(values)] })).await?;
        let uri = text(&made["uri"]).ok_or_else(|| Error::Data("Spotify gave no playlist address".into()))?;
        let add = json!({ "kind": "ADD", "add": { "addFirst": true, "items": [
            { "uri": uri, "attributes": { "timestamp": now_ms().to_string(), "public": public } }] } });
        self.change_list(&format!("user/{user}/rootlist/changes"), &delta(add)).await?;
        Ok(uri)
    }

    pub async fn rename_playlist(&self, playlist: &str, name: &str, description: &str) -> Result<()> {
        let values = json!({ "name": name, "description": description });
        self.change_list(&format!("playlist/{}/changes", id(playlist)), &delta(attributes(values))).await.map(drop)
    }

    pub async fn add_to_playlist(&self, playlist: &str, tracks: &[String]) -> Result<()> {
        // As many as go at once.
        for some in tracks.chunks(100) {
            let place = json!({ "moveType": "BOTTOM_OF_PLAYLIST", "fromUid": null });
            self.mutate("addToPlaylist", json!({ "playlistItemUris": some, "playlistUri": playlist, "newPosition": place, "interactionId": null })).await?;
        }
        Ok(())
    }

    pub async fn remove_from_playlist(&self, playlist: &str, track: &str) -> Result<()> {
        let uids = self.playlist_uids(playlist, track).await?;
        if uids.is_empty() {
            return Ok(());
        }
        self.mutate("removeFromPlaylist", json!({ "playlistUri": playlist, "uids": uids })).await
    }

    /// Takes a playlist out of the library, which is how Spotify deletes one's own.
    pub async fn delete_playlist(&self, playlist: &str) -> Result<()> {
        self.signed()?;
        let url = format!("https://api.spotify.com/v1/playlists/{}/followers", id(playlist));
        self.send(|http| http.delete(&url)).await.map(drop)
    }

    pub async fn recent(&self) -> Result<Vec<Track>> {
        self.signed()?;
        let value = self.query("recents", json!({ "uris": [format!("{SCHEME}list:recents:page")], "offset": 0, "limit": 100 })).await?;
        let played = |row: &Value| Some(Track { played_at: parse::millis(&row["playedAt"]["isoString"]), ..parse::trait_item(&row["entity"])?.track? });
        let mut remote: Vec<Track> = list(&value["data"]["lists"][0]["items"]["items"]).iter().filter_map(played).collect();
        // That list may not say when; the public API does for the last fifty. Days are only a nicety.
        if remote.iter().any(|track| track.played_at == 0)
            && let Ok(answer) = self.read("https://api.spotify.com/v1/me/player/recently-played?limit=50").await
            && let Ok(answer) = serde_json::from_str::<Value>(&answer)
        {
            let mut times = HashMap::new();
            for row in list(&answer["items"]) {
                times.entry(row["track"]["uri"].as_str().unwrap_or_default()).or_insert_with(|| parse::millis(&row["played_at"]));
            }
            for track in remote.iter_mut().filter(|track| track.played_at == 0) {
                track.played_at = times.get(track.uri.as_str()).copied().unwrap_or(0);
            }
        }
        // Spotify does not know what sounds here.
        Ok(merge(self.account(Service::Spotify, |account| account.history.clone()), remote))
    }
}

fn attributes(values: Value) -> Value {
    json!({ "kind": "UPDATE_LIST_ATTRIBUTES", "updateListAttributes": { "newAttributes": { "values": values } } })
}

fn delta(operation: Value) -> Value {
    json!({ "deltas": [{ "ops": [operation], "info": { "source": { "client": "WEBPLAYER" } } }] })
}

/// By when each was played, and once each. Those that do not say when go with the one before.
fn merge(here: Vec<Track>, mut remote: Vec<Track>) -> Vec<Track> {
    let mut last = 0;
    for track in &mut remote {
        last = if track.played_at > 0 { track.played_at } else { last };
        track.played_at = last;
    }
    let mut all = [here, remote].concat();
    all.sort_by_key(|track| std::cmp::Reverse(track.played_at));
    let mut seen = HashSet::new();
    all.retain(|track| seen.insert(track.uri.clone()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_that_did_not_come_is_not_an_empty_one() {
        let empty = json!({ "items": [] });
        assert_eq!(rows(&json!({}), &empty).unwrap().len(), 0);
        let refused = json!({ "data": { "me": null }, "errors": [{ "message": "not now" }] });
        assert_eq!(rows(&refused, &refused["data"]["me"]["libraryV3"]).unwrap_err().to_string(), "not now");
    }

    #[test]
    fn what_was_played_here_goes_where_it_was_played_and_nothing_twice() {
        let list = |played: &[(&str, u64)]| played.iter().map(|(uri, at)| Track { uri: (*uri).into(), played_at: *at, ..Track::default() }).collect::<Vec<_>>();
        let order = |here: &[_], remote: &[_]| merge(list(here), list(remote)).iter().map(|track| track.uri.clone()).collect::<String>();
        assert_eq!(order(&[("x", 9), ("a", 5), ("b", 1)], &[("c", 7), ("a", 4), ("d", 2)]), "xcadb");
        assert_eq!(order(&[("x", 6)], &[("a", 7), ("b", 0), ("c", 3)]), "abxc");
        assert_eq!(order(&[("x", 6)], &[("a", 0), ("x", 0)]), "xa");
        assert_eq!(order(&[], &[("a", 0)]), "a");
        assert_eq!(order(&[("a", 1)], &[]), "a");
    }
}
