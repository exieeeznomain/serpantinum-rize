use crate::{Lists, Track};
use regex::Regex;
use reqwest::{Client, Url};
use serde_json::Value;
use std::time::Duration;
pub type Imported = Result<Vec<(String, Vec<Track>)>, String>;
const EMPTY: &str = "Не удалось прочитать треки";
const LIMIT: usize = 1000;

fn track(title: &str, artist: &str, duration: u64, cover: &str) -> Track {
    let (title, artist) = (title.trim(), artist.trim());
    Track {
        id: format!("lookup:{artist}\n{title}"),
        title: title.into(),
        artist: artist.into(),
        duration,
        cover: cover.into(),
        thumbnail: cover.into(),
        url: String::new(),
        platform: "lookup".into(),
    }
}
fn string<'a>(v: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|k| v[*k].as_str().filter(|s| !s.is_empty()))
        .unwrap_or_default()
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub fn items(rows: &Value) -> Vec<Track> {
    array(rows)
        .iter()
        .filter_map(|v| {
            let v = v.get("track").unwrap_or(v);
            let title = string(v, &["title", "name", "trackName", "track_name"]);
            if title.is_empty() {
                return None;
            }
            let mut artist = string(
                v,
                &["artistName", "artist", "subtitle", "artist_name", "artists"],
            )
            .to_owned();
            if artist.is_empty() {
                artist = string(&v["artist"], &["name"]).to_owned()
            }
            if artist.is_empty() {
                artist = array(v.get("artists").unwrap_or(&v["subtitleLinks"]))
                    .iter()
                    .map(|a| a.as_str().unwrap_or_else(|| string(a, &["name", "title"])))
                    .collect::<Vec<_>>()
                    .join(", ");
            }
            let mut cover = string(
                v,
                &[
                    "cover",
                    "thumbnail",
                    "coverUri",
                    "artworkUrl100",
                    "coverUrl",
                ],
            )
            .to_owned();
            if cover.is_empty() {
                cover = string(&v["album"], &["cover_medium", "cover"]).into()
            }
            if cover.is_empty() {
                cover = string(&v["artwork"]["dictionary"], &["url"]).into()
            }
            if cover.contains("%%") {
                cover = format!("https://{}", cover.replace("%%", "400x400"))
            }
            cover = cover
                .replace("{w}", "400")
                .replace("{h}", "400")
                .replace("{f}", "jpg")
                .replace("{c}", "bb");
            if !cover.starts_with("https://") {
                cover.clear()
            }
            let duration = v["durationMs"]
                .as_u64()
                .or(v["duration_ms"].as_u64())
                .map(|n| n / 1000)
                .unwrap_or_else(|| {
                    let n = v["duration"].as_u64().unwrap_or(0);
                    if n > 86400 || v.get("contentDescriptor").is_some() {
                        n / 1000
                    } else {
                        n
                    }
                });
            Some(track(title, &artist, duration, &cover))
        })
        .take(LIMIT)
        .collect()
}
fn batch(name: &str, mut rows: Vec<Track>) -> Imported {
    rows.retain(|t| !t.title.is_empty());
    if rows.is_empty() {
        return Err(EMPTY.into());
    }
    Ok(vec![(
        if name.trim().is_empty() {
            "Импорт"
        } else {
            name.trim()
        }
        .to_string(),
        rows,
    )])
}
fn payload(html: &str, id: &str) -> Result<Value, String> {
    let re = Regex::new(&format!(
        r#"(?s)<script[^>]*id=["']{id}["'][^>]*>(.*?)</script>"#
    ))
    .unwrap();
    let data = re.captures(html).ok_or(EMPTY)?;
    serde_json::from_str(&data[1]).map_err(|_| EMPTY.into())
}
fn spotify(data: &Value) -> Imported {
    let props = &data["props"]["pageProps"];
    for path in [
        "/state/data/entity",
        "/state/data/playlist",
        "/data/playlist",
        "/tracks",
    ] {
        if let Some(v) = props.pointer(path) {
            let rows = items(v.get("trackList").unwrap_or(&v["items"]));
            if !rows.is_empty() {
                return batch(string(v, &["title", "name"]), rows);
            }
        }
    }
    Err(EMPTY.into())
}
fn apple(data: &Value) -> Imported {
    let mut name = "Apple Music";
    let mut tracks = vec![];
    for page in array(&data["data"]) {
        for section in array(&page["data"]["sections"]) {
            match section["itemKind"].as_str() {
                Some("containerDetailHeaderLockup") => {
                    name = string(&section["items"][0], &["title"])
                }
                Some("trackLockup") => tracks.extend(items(&section["items"])),
                _ => (),
            }
        }
    }
    batch(name, tracks)
}

type AppleRow = (String, String, u64, String, String);

fn apple_rows(rows: Vec<AppleRow>, minimum: usize) -> Result<Vec<Track>, String> {
    if rows.len() < minimum {
        return Err("Apple Music вернула неполный список".into());
    }
    let mut seen = std::collections::HashMap::new();
    rows.into_iter()
        .map(|(title, artist, ms, art, id)| {
            if title.trim().is_empty() || id.is_empty() {
                return Err("Apple Music: нет данных трека".into());
            }
            let image = Url::parse(&art)
                .ok()
                .filter(|u| {
                    u.scheme() == "https"
                        && u.host_str()
                            .is_some_and(|host| host.ends_with(".mzstatic.com"))
                })
                .map(|_| {
                    art.replace("{w}", "400")
                        .replace("{h}", "400")
                        .replace("{f}", "jpg")
                        .replace("{c}", "bb")
                })
                .unwrap_or_default();
            let mut row = track(&title, &artist, ms / 1000, &image);
            let n = seen.entry(id.clone()).or_insert(0);
            *n += 1;
            row.id = if *n == 1 {
                format!("am_{id}")
            } else {
                format!("am_{id}_{n}")
            };
            Ok(row)
        })
        .collect()
}

async fn apple_playlist(client: &Client, url: &Url, segments: &[&str]) -> Imported {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    let html = fetch(client, url.as_str()).await?;
    let mut preview = apple(&payload(&html, "serialized-server-data")?)?;
    let minimum = preview[0].1.len();
    if minimum < 300 {
        return Ok(preview);
    }
    let country = segments.first().copied().unwrap_or("");
    let id = segments.last().copied().unwrap_or("");
    if country.len() != 2
        || !country.bytes().all(|b| b.is_ascii_lowercase())
        || !segments.contains(&"playlist")
        || !id.starts_with("pl.")
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("Нужна полная ссылка Apple Music".into());
    }
    // MusicKit runs only for playlists that reach Apple's HTML preview limit.
    let error = "Apple Music: нужен Firefox для полного импорта";
    let mut child = tokio::process::Command::new("python3")
        .args(["-I", "-c", include_str!("../apple_catalog.py"), country, id])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Для импорта нужен Python 3")?;
    let mut input = child.stdin.take().ok_or(error)?;
    input
        .write_all(include_bytes!(
            "../assets/apple-playlist.js"
        ))
        .await
        .map_err(|_| error)?;
    drop(input);
    let result = child.wait_with_output().await.map_err(|_| error)?;
    if !result.status.success() {
        return Err(if result.status.code() == Some(2) {
            error
        } else {
            "Apple Music: повтори полный импорт"
        }
        .into());
    }
    let rows = serde_json::from_slice(&result.stdout).map_err(|_| EMPTY)?;
    preview[0].1 = apple_rows(rows, minimum)?;
    Ok(preview)
}

// The native Votify search occasionally returns no rows for a valid query.
// Only then start the optional metadata helper. No media files are downloaded.
pub async fn videos(service: &crate::SearchService, query: &str, limit: usize) -> Vec<Track> {
    if let Ok(rows) =
        tokio::time::timeout(Duration::from_secs(3), service.search_youtube(query, limit)).await
    {
        if !rows.is_empty() {
            return rows;
        }
    }
    video_metadata(query, limit).await
}
pub async fn video_metadata(query: &str, limit: usize) -> Vec<Track> {
    let spec = format!("ytsearch{limit}:{query}");
    tokio::time::timeout(Duration::from_secs(10), flat(&spec, true))
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|mut v| v.pop())
        .map(|(_, rows)| rows)
        .unwrap_or_default()
}
async fn flat(url: &str, youtube: bool) -> Imported {
    let path = std::env::current_exe().unwrap().with_file_name("yt-dlp");
    let local = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join(".local/share")
        })
        .join("votify-dock/yt-dlp");
    let mut cmd = tokio::process::Command::new(if path.is_file() {
        path
    } else if local.is_file() {
        local
    } else {
        "yt-dlp".into()
    });
    let output = cmd
        .kill_on_drop(true)
        .args([
            "--ignore-config",
            "--flat-playlist",
            "--skip-download",
            "--dump-single-json",
            "--playlist-end",
            "1000",
            "--no-warnings",
            "--",
            url,
        ])
        .output()
        .await
        .map_err(|_| "Не найден yt-dlp")?;
    let data: Value = serde_json::from_slice(&output.stdout).map_err(|_| EMPTY)?;
    let rows = array(&data["entries"])
        .iter()
        .filter_map(|item| {
            let title = item["title"].as_str()?;
            if matches!(title, "[Private video]" | "[Deleted video]") {
                return None;
            }
            let mut t = track(
                title,
                string(item, &["artist", "uploader", "channel"]),
                item["duration"].as_f64().unwrap_or(0.) as u64,
                string(item, &["thumbnail"]),
            );
            if youtube {
                t.id = item["id"].as_str()?.to_owned();
                t.platform = "youtube".into();
                t.cover = format!("https://img.youtube.com/vi/{}/hqdefault.jpg", t.id);
                t.thumbnail = t.cover.clone();
            }
            Some(t)
        })
        .collect();
    batch(string(&data, &["title"]), rows)
}

async fn fetch(client: &Client, url: &str) -> Result<String, String> {
    let res = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| "Плейлист недоступен")?;
    res.text().await.map_err(|_| EMPTY.into())
}
async fn link(raw: &str) -> Imported {
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/130.0.0.0 Safari/537.36",
        )
        .build()
        .map_err(|_| "Нет сети")?;
    let mut url = Url::parse(raw.trim()).map_err(|_| "Проверь ссылку")?;
    if matches!(
        url.host_str(),
        Some("spotify.link" | "deezer.page.link" | "link.deezer.com" | "on.soundcloud.com")
    ) && url.scheme() == "https"
    {
        url = client
            .get(url)
            .send()
            .await
            .map_err(|_| "Проверь ссылку")?
            .url()
            .clone();
    }
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Нужна HTTPS-ссылка".into());
    }
    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_start_matches("www.");
    let segments: Vec<_> = url.path().trim_matches('/').split('/').collect();
    let after = |key| {
        segments
            .windows(2)
            .find(|s| s[0] == key)
            .map(|s| s[1])
            .ok_or("Нужна ссылка на плейлист")
    };
    match host {
        "open.spotify.com" | "spotify.com" => {
            let id = after("playlist")?;
            let html = fetch(
                &client,
                &format!("https://open.spotify.com/embed/playlist/{id}"),
            )
            .await?;
            spotify(&payload(&html, "__NEXT_DATA__")?)
        }
        "music.apple.com" | "itunes.apple.com" => apple_playlist(&client, &url, &segments).await,
        "deezer.com" => {
            let id = after("playlist")?;
            let json = fetch(
                &client,
                &format!("https://api.deezer.com/playlist/{id}?limit=1000"),
            )
            .await?;
            let data: Value = serde_json::from_str(&json).map_err(|_| EMPTY)?;
            batch(string(&data, &["title"]), items(&data["tracks"]["data"]))
        }
        "music.yandex.ru" | "music.yandex.com" | "music.yandex.kz" | "music.yandex.by" => {
            let id = after("playlists")?;
            let endpoint = if let Ok(user) = after("users") {
                format!("users/{user}/playlists/{id}")
            } else {
                format!("playlist/{id}")
            };
            let api = format!("https://api.music.yandex.net/{endpoint}");
            if let Ok(json) = fetch(&client, &api).await {
                if let Ok(data) = serde_json::from_str::<Value>(&json) {
                    let v = &data["result"];
                    if let Ok(result) = batch(string(v, &["title"]), items(&v["tracks"])) {
                        return Ok(result);
                    }
                }
            }
            let data = crate::import::ImportService::new()
                .import_yandex(url.as_str())
                .await
                .ok_or(EMPTY)?;
            batch(
                &data.name,
                data.tracks
                    .iter()
                    .map(|t| track(&t.title, &t.artist, t.duration, &t.cover))
                    .collect(),
            )
        }
        "youtube.com" | "music.youtube.com" | "m.youtube.com" | "youtu.be" => {
            let (_, id) = url
                .query_pairs()
                .find(|(key, _)| key == "list")
                .ok_or("Нет номера плейлиста")?;
            flat(
                &format!(
                    "https://www.youtube.com/playlist?list={}",
                    urlencoding::encode(&id)
                ),
                true,
            )
            .await
        }
        "soundcloud.com" | "m.soundcloud.com" => flat(url.as_str(), false).await,
        _ => Err("Сервис не поддерживается".into()),
    }
}

pub async fn read(input: String) -> Imported {
    let input = input.trim();
    if !input.starts_with("https://") || input.chars().any(char::is_whitespace) {
        return Err("Вставь одну HTTPS-ссылку на плейлист".into());
    }
    let apple = Url::parse(input)
        .is_ok_and(|u| matches!(u.host_str(), Some("music.apple.com" | "itunes.apple.com")));
    tokio::time::timeout(
        Duration::from_secs(if apple { 105 } else { 45 }),
        link(input),
    )
    .await
    .map_err(|_| "Время ожидания истекло")?
}
pub fn merge(lists: &mut Lists, batches: Vec<(String, Vec<Track>)>) -> String {
    let mut first = None;
    for (name, tracks) in batches {
        let base = if name.trim().is_empty() {
            "Импорт"
        } else {
            name.trim()
        };
        let mut key = base.to_string();
        let mut n = 1;
        while lists.contains_key(&key) {
            n += 1;
            key = format!("{base} ({n})");
        }
        first.get_or_insert(key.clone());
        lists.insert(key, tracks);
    }
    first.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn links_only() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for text in [
            "Артист — Трек",
            "file:///playlist.txt",
            "https://example.com/list",
            "https://music.youtube.com/playlist",
        ] {
            assert!(rt.block_on(read(text.into())).is_err())
        }
        let mut lists = Lists::new();
        for name in ["A", "A (2)"] {
            assert_eq!(
                merge(
                    &mut lists,
                    batch("A", vec![track("Трек", "", 0, "")]).unwrap()
                ),
                name
            );
        }
    }
    #[test]
    fn apple_preserves_repeats_and_large_playlists() {
        let row = (
            "Song".into(),
            "Artist".into(),
            123456,
            "https://is1.mzstatic.com/{w}x{h}.jpg".into(),
            "42".into(),
        );
        assert!(apple_rows(vec![row.clone()], 300).is_err());
        let rows = apple_rows(vec![row; 1001], 300).unwrap();
        assert_eq!(rows.len(), 1001);
        assert_eq!(rows[0].id, "am_42");
        assert_eq!(rows[1000].id, "am_42_1001");
        assert_eq!(rows[0].duration, 123);
        assert!(rows[0].cover.ends_with("400x400.jpg"));
    }
    #[test]
    fn services() {
        let s = serde_json::json!({"props":{"pageProps":{"state":{"data":{"entity":{"trackList":[{"title":"Song","subtitle":"Artist"}]}}}}}});
        assert_eq!(spotify(&s).unwrap()[0].1[0].artist, "Artist");
        let a = serde_json::json!({"data":[{"data":{"sections":[{"itemKind":"trackLockup","items":[{"title":"Song","duration":120000,"artistName":"Artist"}]}]}}]});
        assert_eq!(apple(&a).unwrap()[0].1[0].duration, 120);
    }
}
