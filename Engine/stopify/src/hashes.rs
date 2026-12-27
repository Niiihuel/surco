//! The hashes that name each query to Spotify, and how to find them again in the web player's
//! own code when a deploy rotates them. Taken from Surco's `surco-spotify`.

use std::collections::HashMap;

/// Each operation with the hash the web player sent when this was written (2026-12-22).
pub const DEFAULT: [(&str, &str); 21] = [
    ("searchTopResultsList", "9b9c72708a3011ad2d446250be050e7bb195e92feb7dd31a33852b4ecfdeebbd"),
    ("home", "b15801631eddd11480e2ffff75f2e7e68678c3f2fa4e9893829ee6b7dff1ff0b"),
    ("browseAll", "dbd8b55e09a58afc52eab438bc228ba28fd72ac2f2148c6c26354980e4579001"),
    ("browsePage", "b59fec47e2f28e739e0932e3213132c4feea2d7b0c931872d7d636e83f9d4796"),
    ("getAlbum", "0b6ce3511e1b02e4a40fa95440f992acbe85080eb308af9194322d708fc1914f"),
    ("fetchPlaylist", "5c94045b048151be305a86df3e5c339309cbe07082e2f7975dbf14b055b06e6b"),
    ("queryArtistOverview", "eafb1620d783ece118e72fbfede2b0064483e029d3c1aafafa1c2de0e25a89e7"),
    ("queryArtistDiscographyAll", "5e07d323febb57b4a56a42abbf781490e58764aa45feb6e3dc0591564fc56599"),
    ("queryShowMetadataV2", "7bf63b90dd8f0390e0973bf9ad40ee340732153ee45d942d251183aaa35d4714"),
    ("queryPodcastEpisodes", "3539d746cf882f3909660de40b4ef472b3f5893a0761d617c282541de5d412c5"),
    ("decorateContextTracks", "383de00240775c39a6afe0b1055dc562b2a3930894201f9762f3fc32a74971c7"),
    ("canvas", "575138ab27cd5c1b3e54da54d0a7cc8d85485402de26340c2145f0f6bb5e7a9f"),
    ("libraryV3", "83c39c86ce0bd2f045ba068154ef1bf7a75483951fa1c7f1bf28a77b9540f38c"),
    ("fetchLibraryTracks", "087278b20b743578a6262c2b0b4bcd20d879c503cc359a2285baf083ef944240"),
    ("areEntitiesInLibrary", "134337999233cc6fdd6b1e6dbf94841409f04a946c5c7b744b09ba0dfe5a85ed"),
    ("addToLibrary", "896ebcb47815681340860d121cb5d494e157e2a78d3950385cd54e0393c67148"),
    ("removeFromLibrary", "896ebcb47815681340860d121cb5d494e157e2a78d3950385cd54e0393c67148"),
    ("addToPlaylist", "b907ad6b088d5bf7680fa81198996d58398c2d55dfcdf59fcc959e0be98a418a"),
    ("removeFromPlaylist", "b907ad6b088d5bf7680fa81198996d58398c2d55dfcdf59fcc959e0be98a418a"),
    ("recents", "94be830be40f0f3759ef83a4ea6e4dd1bef1f6108f7502c11ee1fa7fb1bb1658"),
    ("profileAttributes", "08ffb4730af3746e04a8301396f20875dbbce10c75243803091a9274eacc8ac0"),
];

/// Lazy chunks that hold operations; every other operation is in the main script.
const WORDS: [&str; 6] = ["browse", "search", "artist", "album", "track", "playlist"];

/// The hash the code names `operation` by: `"<operation>","query","<64 hex>"`.
pub fn find(code: &str, operation: &str) -> Option<String> {
    ["query", "mutation"].iter().find_map(|kind| {
        let before = format!("\"{operation}\",\"{kind}\",\"");
        code.match_indices(&before).find_map(|(at, _)| {
            let start = at + before.len();
            let hash = code.get(start..start + 64)?;
            let closed = code.as_bytes().get(start + 64) == Some(&b'"');
            (closed && hex(hash)).then(|| hash.to_owned())
        })
    })
}

/// Download addresses of the lazy chunks that hold operations.
pub fn chunks(code: &str) -> Vec<String> {
    // Webpack keeps a chunk's name and its hash under one number: `<n>:"<name>"`, `<n>:"<8 hex>"`.
    // Scripts and stylesheets each have a map by the same numbers: every hash is tried.
    let (mut names, mut hashes) = (HashMap::new(), HashMap::<&str, Vec<&str>>::new());
    for (at, _) in code.match_indices(":\"") {
        let digits = code[..at].bytes().rev().take_while(u8::is_ascii_digit).count();
        let rest = &code[at + 2..];
        let Some(end) = rest.find('"').filter(|end| *end <= 64) else { continue };
        let (id, value) = (&code[at - digits..at], &rest[..end]);
        if digits == 0 {
            continue;
        }
        if value.len() == 8 && hex(value) {
            hashes.entry(id).or_default().push(value);
        } else if WORDS.iter().any(|word| value.contains(word))
            && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            names.insert(id, value);
        }
    }
    names
        .iter()
        .flat_map(|(id, name)| {
            hashes
                .get(id)
                .into_iter()
                .flatten()
                .map(move |hash| format!("https://open.spotifycdn.com/cdn/build/web-player/{name}.{hash}.js"))
        })
        .collect()
}

/// Where the page loads the web player's main script from.
pub fn build(page: &str) -> Option<String> {
    const START: &str = "https://open.spotifycdn.com/cdn/build/web-player/web-player.";
    // The stylesheet shares the name: only `web-player.<8 hex>.js` is the script.
    page.match_indices(START).find_map(|(at, _)| {
        let hash = page.get(at + START.len()..at + START.len() + 8)?;
        let tail = page.get(at + START.len() + 8..)?;
        (hex(hash) && tail.starts_with(".js")).then(|| format!("{START}{hash}.js"))
    })
}

fn hex(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "dd4baf2c2759133c5422531bda654eadd8363589991778e0496abb8b9d9a40bc";

    #[test]
    fn find_reads_queries_and_mutations_and_refuses_bad_hashes() {
        assert_eq!(find(&format!("x(\"home\",\"query\",\"{HASH}\")"), "home").as_deref(), Some(HASH));
        assert_eq!(find(&format!("x(\"addToLibrary\",\"mutation\",\"{HASH}\")"), "addToLibrary").as_deref(), Some(HASH));
        assert_eq!(find(&format!("\"home\",\"query\",\"{}\"", &HASH[..63]), "home"), None);
        assert_eq!(find(&format!("\"home\",\"query\",\"{}\"", HASH.to_uppercase()), "home"), None);
    }

    #[test]
    fn chunks_and_build_name_the_scripts() {
        let code = "a({1:\"xpui-routes-search\",2:\"xpui-routes-home\"},{1:\"0a1b2c3d\",2:\"11111111\"})";
        assert_eq!(chunks(code), ["https://open.spotifycdn.com/cdn/build/web-player/xpui-routes-search.0a1b2c3d.js"]);
        let page = r#"<link href="https://open.spotifycdn.com/cdn/build/web-player/web-player.09cab49b.css"/><script src="https://open.spotifycdn.com/cdn/build/web-player/web-player.630c22ed.js">"#;
        assert_eq!(build(page).as_deref(), Some("https://open.spotifycdn.com/cdn/build/web-player/web-player.630c22ed.js"));
    }
}
