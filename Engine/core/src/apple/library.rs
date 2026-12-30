//! The signed-in listener: library, likes and history.

use serde_json::json;

use super::parse::{library_entry, track};
use super::AppleMusic;
use crate::models::{LibraryEntry, Profile, Sheet, Track};
use crate::parse::{id, list, text};
use crate::service::Service;
use crate::{Error, Result, now_ms};

impl AppleMusic {
    pub async fn sign_in(&self, token: &str) -> Result<()> {
        // The browser hands cookies as `media-user-token=…`; the API wants only the value.
        let token = token.trim().strip_prefix("media-user-token=").unwrap_or(token.trim());
        if token.is_empty() {
            return Err(Error::Auth("no media-user-token in that text".into()));
        }
        self.store.update(|saved| saved.account_mut(Service::AppleMusic).login = token.to_owned())?;
        let profile = match self.profile().await {
            Ok(profile) => profile,
            Err(error) => {
                let _ = self.store.update(|saved| saved.account_mut(Service::AppleMusic).login.clear());
                return Err(error);
            }
        };
        self.enter(Service::AppleMusic, token.to_owned(), profile)?;
        if let Ok(storefront) = self.load_storefront().await {
            let _ = self.store.update(|saved| saved.apple_storefront = storefront);
        }
        Ok(())
    }

    pub async fn sign_out(&self) -> Result<()> {
        self.leave(Service::AppleMusic)
    }

    async fn load_storefront(&self) -> Result<String> {
        let page = self.library_get("storefront", &[]).await?;
        Ok(text(&page["data"][0]["id"]).unwrap_or_else(|| self.storefront()))
    }

    pub async fn profile(&self) -> Result<Profile> {
        let page = self.library_get("account", &[]).await?;
        let id = text(&page["data"][0]["id"]).unwrap_or_else(|| "apple".into());
        // `/me/social-profile` has no name. The personal profile does.
        let social = self.library_get("social/profile", &[]).await.unwrap_or_default();
        let attrs = &social["data"][0]["attributes"];
        let profile = Profile {
            name: text(&attrs["name"]).filter(|name| !name.is_empty()).unwrap_or_else(|| "Apple Music".into()),
            avatar_url: super::parse::artwork(attrs["artwork"]["url"].as_str()),
            id,
        };
        self.know(Service::AppleMusic, profile.clone())?;
        Ok(profile)
    }

    pub fn signed_in(&self) -> bool {
        !self.account(Service::AppleMusic, |account| account.login.is_empty())
    }

    pub async fn library(&self) -> Result<Vec<LibraryEntry>> {
        let (playlists, albums, artists) = tokio::join!(
            self.library_list("playlists", "library-playlists"),
            self.library_list("albums", "library-albums"),
            self.library_list("artists", "library-artists"),
        );
        let mut entries = playlists?;
        entries.extend(albums?);
        entries.extend(artists?);
        Ok(entries)
    }

    /// What is in the library has its own addresses (`l.`, `p.` and `r.`), which the catalog does not know.
    pub(super) async fn library_sheet(&self, kind: &str, id: &str) -> Result<Sheet> {
        let path = format!("library/{kind}s/{id}");
        let page = self.library_get(&path, &[]).await?;
        let node = list(&page["data"]).first().ok_or_else(|| super::parse::missing(kind))?;
        let own = super::parse::item(node);
        let mut sheet = Sheet {
            name: text(&node["attributes"]["name"]).unwrap_or_default(),
            owner: text(&node["attributes"]["artistName"]).unwrap_or_default(),
            cover_url: own.and_then(|item| item.cover_url),
            ..Sheet::default()
        };
        if kind == "artist" {
            let albums = self.library_get(&format!("{path}/albums"), &[("limit", "100")]).await?;
            sheet.sections = vec![super::parse::section("Albums", list(&albums["data"]))];
        } else {
            sheet.tracks = self.library_tracks(&format!("{kind}s/{id}/tracks")).await?;
            sheet.detail = crate::parse::counted(sheet.tracks.len());
        }
        Ok(sheet)
    }

    async fn library_list(&self, path: &str, type_name: &str) -> Result<Vec<LibraryEntry>> {
        let mut out = Vec::new();
        let mut offset = 0;
        loop {
            let limit = "100";
            let at = offset.to_string();
            let page = self.library_get(&format!("library/{path}"), &[("limit", limit), ("offset", at.as_str())]).await?;
            let chunk = list(&page["data"]);
            if chunk.is_empty() {
                break;
            }
            offset += chunk.len();
            out.extend(chunk.iter().filter_map(|node| {
                let mut copy = node.clone();
                if copy["type"].is_null() {
                    copy["type"] = json!(type_name);
                }
                let added = copy["attributes"]["dateAdded"].as_str().and_then(|day| chrono::DateTime::parse_from_rfc3339(day).ok());
                library_entry(&copy, added.map_or_else(now_ms, |day| day.timestamp_millis() as u64))
            }));
            if page["next"].is_null() {
                break;
            }
        }
        Ok(out)
    }

    pub async fn liked(&self) -> Result<Vec<Track>> {
        self.library_tracks("songs").await
    }

    pub async fn recent(&self) -> Result<Vec<Track>> {
        let page = self.library_get("recent/played/tracks", &[("limit", "50")]).await?;
        Ok(list(&page["data"]).iter().filter_map(track).collect())
    }

    async fn library_tracks(&self, path: &str) -> Result<Vec<Track>> {
        let mut tracks = Vec::new();
        let mut offset = 0;
        loop {
            let limit = "100";
            let at = offset.to_string();
            let page = self.library_get(&format!("library/{path}"), &[("limit", limit), ("offset", at.as_str())]).await?;
            let chunk = list(&page["data"]);
            if chunk.is_empty() {
                break;
            }
            offset += chunk.len();
            tracks.extend(chunk.iter().filter_map(|node| {
                let mut song = node.clone();
                if song["type"].as_str() == Some("library-songs") {
                    song["type"] = json!("songs");
                }
                track(&song)
            }));
            if page["next"].is_null() {
                break;
            }
        }
        Ok(tracks)
    }

    pub async fn save(&self, uri: &str, on: bool) -> Result<()> {
        let (type_name, kind) = match uri.strip_prefix(super::SCHEME).and_then(|rest| rest.split_once(':')) {
            Some(("track", id)) => ("songs", id),
            Some(("album", id)) => ("albums", id),
            Some(("playlist", id)) => ("playlists", id),
            Some(("artist", id)) => ("artists", id),
            _ => return Err(Error::Data("Apple Music cannot keep that".into())),
        };
        if on {
            let body = json!({ "data": [{ "id": kind, "type": type_name }] });
            self.library_post("library", body).await
        } else {
            let key = format!("ids[{type_name}]");
            self.library_delete("library", &[(key.as_str(), kind)]).await
        }
    }

    pub async fn create_playlist(&self, name: &str, description: &str, _public: bool) -> Result<String> {
        let body = json!({
            "attributes": { "name": name, "description": description },
            "type": "library-playlists"
        });
        let page = self.library_post_value("library/playlists", body).await?;
        let id = text(&page["data"][0]["id"]).ok_or_else(|| Error::Data("Apple Music did not make the playlist".into()))?;
        Ok(format!("{}playlist:{id}", super::SCHEME))
    }

    async fn library_post_value(&self, path: &str, body: serde_json::Value) -> Result<serde_json::Value> {
        let token = self.developer_token().await?;
        let login = super::api::user_token(&self.account(Service::AppleMusic, |account| account.login.clone())).to_owned();
        let url = format!("https://amp-api.music.apple.com/v1/me/{path}");
        let answer = self
            .http
            .post(url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Music-User-Token", login)
            .header("Origin", "https://music.apple.com")
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(answer)
    }

    pub async fn rename_playlist(&self, playlist: &str, name: &str, description: &str) -> Result<()> {
        let id = id(playlist);
        let body = json!({ "attributes": { "name": name, "description": description }, "id": id, "type": "library-playlists" });
        let token = self.developer_token().await?;
        let login = super::api::user_token(&self.account(Service::AppleMusic, |account| account.login.clone())).to_owned();
        let url = format!("https://amp-api.music.apple.com/v1/me/library/playlists/{id}");
        self.http
            .patch(url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Music-User-Token", login)
            .json(&body)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn add_to_playlist(&self, playlist: &str, tracks: &[String]) -> Result<()> {
        let playlist_id = id(playlist);
        let ids: Vec<_> = tracks.iter().filter_map(|uri| uri.strip_prefix(super::SCHEME).and_then(|rest| rest.strip_prefix("track:"))).collect();
        if ids.is_empty() {
            return Ok(());
        }
        let body = json!({ "data": ids.iter().map(|id| json!({ "id": id, "type": "songs" })).collect::<Vec<_>>() });
        let token = self.developer_token().await?;
        let login = super::api::user_token(&self.account(Service::AppleMusic, |account| account.login.clone())).to_owned();
        let url = format!("https://amp-api.music.apple.com/v1/me/library/playlists/{playlist_id}/tracks");
        self.http
            .post(url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Music-User-Token", login)
            .json(&body)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn remove_from_playlist(&self, playlist: &str, track_uri: &str) -> Result<()> {
        let playlist_id = id(playlist);
        let Some(song_id) = track_uri.strip_prefix(super::SCHEME).and_then(|rest| rest.strip_prefix("track:")) else {
            return Ok(());
        };
        let token = self.developer_token().await?;
        let login = super::api::user_token(&self.account(Service::AppleMusic, |account| account.login.clone())).to_owned();
        let url = format!("https://amp-api.music.apple.com/v1/me/library/playlists/{playlist_id}/tracks");
        self.http
            .delete(url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Music-User-Token", login)
            .query(&[("ids[songs]", song_id)])
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn delete_playlist(&self, playlist: &str) -> Result<()> {
        self.save(playlist, false).await
    }
}