//! The hashes that name each query to Spotify, and how to find them again in the web player's
//! own code when a deploy rotates them.

use std::collections::HashMap;

/// Each operation with the hash the web player sent when this was written.
pub const DEFAULT: [(&str, &str); 6] = [
    ("searchDesktop", "dd4baf2c2759133c5422531bda654eadd8363589991778e0496abb8b9d9a40bc"),
    ("queryArtistOverview", "eafb1620d783ece118e72fbfede2b0064483e029d3c1aafafa1c2de0e25a89e7"),
    ("queryArtistDiscographyAll", "5e07d323febb57b4a56a42abbf781490e58764aa45feb6e3dc0591564fc56599"),
    ("getAlbum", "0b6ce3511e1b02e4a40fa95440f992acbe85080eb308af9194322d708fc1914f"),
    ("getTrack", "e7b1bf4e95cb3d733d48b442f93006e9712fd504e8b88d7a82e6e3bac9306a6b"),
    ("fetchPlaylist", "9d10e82a075b6d371a5a8161fc8b1b802ca55971d52bb79d127a0251a432c57e"),
];

/// Chunks of the player's code that hold the catalog's operations.
const WORDS: [&str; 5] = ["search", "artist", "album", "track", "playlist"];

/// The hash the code names `operation` by: `"<operation>","query","<64 hex>"`.
pub fn find(code: &str, operation: &str) -> Option<String> {
    let before = format!("\"{operation}\",\"query\",\"");
    code.match_indices(&before).find_map(|(at, _)| {
        let start = at + before.len();
        let hash = code.get(start..start + 64)?;
        let closed = code.as_bytes().get(start + 64) == Some(&b'"');
        (closed && hex(hash)).then(|| hash.to_owned())
    })
}

/// Download addresses of the lazy chunks that hold the catalog's operations.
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
            hashes.get(id).into_iter().flatten().map(move |hash| {
                format!("https://open.spotifycdn.com/cdn/build/web-player/{name}.{hash}.js")
            })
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
    fn find_reads_the_hash_the_code_names_the_operation_by() {
        let code = format!("x({{name:\"searchDesktop\",op:\"query\"}},\"searchDesktop\",\"query\",\"{HASH}\")");
        assert_eq!(find(&code, "searchDesktop").as_deref(), Some(HASH));
        assert_eq!(find(&code, "getAlbum"), None);
    }

    #[test]
    fn find_refuses_a_hash_that_is_short_or_not_lowercase_hex() {
        let short = format!("\"getAlbum\",\"query\",\"{}\"", &HASH[..63]);
        let upper = format!("\"getAlbum\",\"query\",\"{}\"", HASH.to_uppercase());
        assert_eq!(find(&short, "getAlbum"), None);
        assert_eq!(find(&upper, "getAlbum"), None);
    }

    #[test]
    fn chunks_name_only_the_catalog_chunks_with_their_hashes() {
        let code = "a({1:\"xpui-routes-search\",2:\"xpui-routes-home\",3:\"xpui-routes-artist\"},{1:\"0a1b2c3d\",2:\"11111111\",3:\"aabbccdd\"})";
        let mut urls = chunks(code);
        urls.sort();
        assert_eq!(
            urls,
            [
                "https://open.spotifycdn.com/cdn/build/web-player/xpui-routes-artist.aabbccdd.js",
                "https://open.spotifycdn.com/cdn/build/web-player/xpui-routes-search.0a1b2c3d.js",
            ]
        );
    }

    #[test]
    fn build_finds_the_main_script_the_page_names() {
        let page = r#"<link href="https://open.spotifycdn.com/cdn/build/web-player/web-player.09cab49b.css"/><script src="https://open.spotifycdn.com/cdn/build/web-player/web-player.630c22ed.js"></script>"#;
        assert_eq!(
            build(page).as_deref(),
            Some("https://open.spotifycdn.com/cdn/build/web-player/web-player.630c22ed.js")
        );
    }
}
