use crate::{imports, SearchService, Track};
use serde_json::{json, Value};
use std::{collections::HashSet, sync::LazyLock, time::Duration};

static HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .user_agent(
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/130.0.0.0 Safari/537.36",
        )
        .build()
        .unwrap()
});

fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'ё' | 'э' => 'е',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn rank(rows: Vec<Track>, query: &str, limit: usize) -> Vec<Track> {
    let q = normalize(query);
    let words: Vec<_> = q.split_whitespace().collect();
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut scored = vec![];
    for t in rows {
        if !(30..=900).contains(&t.duration) {
            continue;
        }
        let title = normalize(&t.title);
        let artist = normalize(t.artist.trim_end_matches(" - Topic"));
        let key = format!("{artist} {title}");
        if title.is_empty() || artist.is_empty() || words.is_empty() {
            continue;
        }
        let has = |text: &str, word: &str| {
            text.split_whitespace()
                .any(|part| part == word || (word.chars().count() >= 3 && part.starts_with(word)))
        };
        let hits = words.iter().filter(|w| has(&key, w)).count();
        if hits == 0 || hits * 3 < words.len() * 2 {
            continue;
        }
        let mut score = 0;
        for w in &words {
            score += if has(&title, w) {
                3
            } else if has(&artist, w) {
                2
            } else {
                0
            };
        }
        if hits == words.len() {
            score += 12
        }
        if title == q || artist == q || key == q || format!("{title} {artist}") == q {
            score += 12
        }
        if [
            "karaoke",
            "кавер",
            "караоке",
            "reaction",
            "реакция",
            "cover",
            "podcast",
            "подкаст",
            "tutorial",
            "обзор",
            "урок",
            "shorts",
            "nightcore",
            "slowed",
            "sped up",
            "bass boosted",
            "клип",
            "топ 10",
        ]
        .iter()
        .any(|bad| {
            !q.contains(bad)
                && (format!(" {title} ").contains(&format!(" {bad} "))
                    || format!(" {artist} ").contains(&format!(" {bad} ")))
        }) {
            continue;
        }
        if [
            "remix",
            "ремикс",
            "instrumental",
            "live",
            "acoustic",
            "reverb",
            "edit",
            "mix",
        ]
        .iter()
        .any(|s| has(&title, s) && !has(&q, s))
        {
            score -= 8
        }
        if !ids.insert(t.id.clone()) || !names.insert((artist, title)) {
            continue;
        }
        scored.push((score, t))
    }
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().take(limit).map(|(_, t)| t).collect()
}

async fn deezer(query: &str) -> Option<Vec<Track>> {
    let data: Value = HTTP
        .get("https://api.deezer.com/search/track")
        .query(&[("q", query), ("limit", "40")])
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    Some(imports::items(&data["data"]))
}

async fn songs(query: &str) -> Option<Vec<Track>> {
    let data:Value=HTTP.post("https://music.youtube.com/youtubei/v1/search?prettyPrint=false")
        .json(&json!({"query":query,"params":"EgWKAQIIAWoKEAoQAxAEEAkQBQ==",
        "context":{"client":{"clientName":"WEB_REMIX","clientVersion":"1.20260707.12.00","hl":crate::locale::youtube().0,"gl":crate::locale::youtube().1}}}))
        .send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
    let mut rows = vec![];
    for shelf in data.pointer("/contents/tabbedSearchResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer/contents")?.as_array()?{
        let Some(items)=shelf["musicShelfRenderer"]["contents"].as_array() else{continue};
        for item in items{
            let r=&item["musicResponsiveListItemRenderer"];
            let columns=&r["flexColumns"];
            let Some(id)=r["playlistItemData"]["videoId"].as_str().or_else(||columns.pointer("/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/navigationEndpoint/watchEndpoint/videoId")?.as_str()) else{continue};
            let text=|i:usize|&columns[i]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"];
            let title=text(0)[0]["text"].as_str().unwrap_or_default();
            let artist=text(1)[0]["text"].as_str().unwrap_or_default();
            let duration=columns.as_array().into_iter().flatten().chain(r["fixedColumns"].as_array().into_iter().flatten())
                .flat_map(|col|col.as_object().into_iter().flat_map(|o|o.values()))
                .flat_map(|v|v["text"]["runs"].as_array().into_iter().flatten())
                .find_map(|v|{let (m,s)=v["text"].as_str()?.trim().split_once(':')?;
                    m.parse::<u64>().ok()?.checked_mul(60)?.checked_add(s.parse::<u64>().ok()?)
                }).unwrap_or(0);
            let cover=r.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails").and_then(Value::as_array)
                .and_then(|a|a.last()).and_then(|v|v["url"].as_str()).map(str::to_owned)
                .unwrap_or_else(||format!("https://img.youtube.com/vi/{id}/hqdefault.jpg"));
            rows.push(Track{id:id.into(),title:title.into(),artist:artist.into(),duration,thumbnail:cover.clone(),cover,url:format!("/api/audio?id={id}"),platform:"youtube".into()});
        }
    }
    Some(rows)
}

// Prefer catalog entries with artist and album art. Generic uploads are a last
// resort and must match the same duration and relevance checks.
pub async fn search(service: &SearchService, q: &str, limit: usize) -> Vec<Track> {
    let (music, other) = tokio::join!(
        tokio::time::timeout(Duration::from_millis(1450), songs(q)),
        tokio::time::timeout(Duration::from_millis(2300), deezer(q))
    );
    let mut rows = music.ok().flatten().unwrap_or_default();
    rows.extend(other.ok().flatten().unwrap_or_default());
    let ranked = rank(rows, q, limit);
    if !ranked.is_empty() {
        return ranked;
    }
    rank(imports::videos(service, q, 25).await, q, limit)
}

// Apple often puts mastering dates and guest credits in the title, while
// YouTube Music stores them separately. Keep mix, live and edit descriptors.
fn song_name(title: &str) -> String {
    static CREDITS: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?i)\s*[\[(](?:feat|ft)\.?\s+[^\])]+[\])]").unwrap());
    static MASTER: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r" (?:[12]\d{3} )?remaster(?:ed)?(?: version)?(?: [12]\d{3})?$").unwrap()
    });
    let name = normalize(&CREDITS.replace_all(title, ""));
    MASTER.replace(&name, "").into_owned()
}

fn performer(name: &str) -> String {
    let value = normalize(name.trim_end_matches(" - Topic"));
    let value = value
        .trim_end_matches("vevo")
        .trim()
        .trim_start_matches("the ");
    match value {
        "kombinatsiya" | "kombinaciya" => "комбинация".into(),
        "秋元 薫" | "秋元薫" => "kaoru akimoto".into(),
        _ => value.to_owned(),
    }
}

fn recording_matches(target: &Track, rows: Vec<Track>) -> Vec<Track> {
    let title = song_name(&target.title);
    if title.is_empty() {
        return vec![];
    }
    let mut artists = vec![performer(&target.artist)];
    artists.extend(
        target
            .artist
            .split([',', '&'])
            .map(performer)
            .filter(|s| !s.is_empty()),
    );
    let mut hits = vec![];
    for row in rows {
        if row.duration == 0 {
            continue;
        }
        let diff = if target.duration > 0 {
            row.duration.abs_diff(target.duration)
        } else {
            0
        };
        if diff > if target.id.starts_with("am_") { 8 } else { 4 } {
            continue;
        }
        let uploader = performer(&row.artist);
        let official = artists.contains(&uploader);
        let full = normalize(&row.title);
        let mut name = full.as_str();
        let mut credited = false;
        for artist in &artists {
            if artist.is_empty() {
                continue;
            }
            if let Some(rest) = full.strip_prefix(&format!("{artist} ")) {
                name = rest;
                credited = true;
                break;
            }
        }
        // A third-party channel needs both the full artist credit and a near-exact duration.
        if !official && !(credited && target.duration > 0 && diff <= 3) {
            continue;
        }
        let mut penalty = 0;
        for suffix in [
            " official lyric video",
            " lyric video",
            " official lyrics",
            " lyrics",
            " текст песни",
            " official audio",
            " original audio",
            " официальное аудио",
            " audio",
            " official music video",
            " official video",
        ] {
            if let Some(rest) = name.strip_suffix(suffix) {
                penalty = if suffix.contains("audio") { 1 } else { 2 };
                name = rest;
                break;
            }
        }
        let exact = name == normalize(&target.title);
        if !exact && song_name(name) != title && song_name(&row.title) != title {
            continue;
        }
        if !exact && target.duration == 0 {
            continue;
        }
        hits.push(((!official, !exact, penalty, diff), row));
    }
    hits.sort_by_key(|(score, _)| *score);
    let mut ids = HashSet::new();
    hits.into_iter()
        .map(|(_, r)| r)
        .filter(|r| ids.insert(r.id.clone()))
        .collect()
}

#[cfg(test)]
fn best_recording(target: &Track, rows: Vec<Track>) -> Option<Track> {
    recording_matches(target, rows).into_iter().next()
}
async fn lookup(service: &SearchService, q: &str) -> Vec<Track> {
    let (music, uploads) = tokio::join!(
        tokio::time::timeout(Duration::from_millis(2800), songs(q)),
        tokio::time::timeout(Duration::from_millis(2800), service.search_youtube(q, 18))
    );
    let mut candidates = music.ok().flatten().unwrap_or_default();
    candidates.extend(uploads.unwrap_or_default());
    candidates
}
pub async fn recordings(t: &Track) -> Vec<Track> {
    let service = SearchService::new();
    let q = format!("{} {}", t.artist, t.title);
    let mut hits = recording_matches(t, lookup(&service, &q).await);
    let mut simple = q.clone();
    if t.id.starts_with("am_") && hits.is_empty() {
        let artist = t.artist.rsplit([',', '&']).next().unwrap_or("").trim();
        simple = format!("{} {}", performer(artist), song_name(&t.title));
        if normalize(&q) != simple {
            hits = recording_matches(t, lookup(&service, &simple).await);
        }
    }
    if hits.is_empty() {
        hits = recording_matches(t, imports::video_metadata(&simple, 20).await);
    }
    hits
}
pub async fn resolve(t: &Track) -> Option<Track> {
    recordings(t).await.into_iter().next()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: &str, title: &str, artist: &str, duration: u64) -> Track {
        Track {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            duration,
            cover: String::new(),
            thumbnail: String::new(),
            platform: "youtube".into(),
            url: String::new(),
        }
    }
    #[test]
    fn apple_versions() {
        let t = row(
            "am_1",
            "All That She Wants (2015 Remastered Version)",
            "Ace of Base",
            211,
        );
        let rows = vec![
            row(
                "bad",
                "All That She Wants (Extended Dub)",
                "Ace of Base",
                211,
            ),
            row("other", "All That She Wants", "Other", 211),
            row(
                "correct",
                "Ace of Base - All That She Wants (Lyric Video)",
                "Ace of Base",
                210,
            ),
        ];
        let hits = recording_matches(&t, rows);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "correct");
        let t = row("am_2", "Ход конем", "Kombinatsiya", 227);
        assert!(best_recording(&t, vec![row("ok", "Ход конем", "Комбинация", 228)]).is_some());
    }
    #[test]
    fn exact_playback() {
        let song = row("lookup", "Deep End", "Fousheé", 141);
        let mut rows = vec![
            row(
                "video",
                "Fousheé - Deep End (Official Video)",
                "Fousheé",
                221,
            ),
            row("wrong", "Deep End", "Someone Else", 141),
            row("long", "Deep End", "Fousheé", 221),
            row("mix", "Deep End (Remix)", "Fousheé", 141),
        ];
        assert!(best_recording(&song, rows.clone()).is_none());
        rows.push(row(
            "match",
            "Fousheé - Deep End (Lyric Video)",
            "Fousheé",
            144,
        ));
        assert_eq!(best_recording(&song, rows).unwrap().id, "match");
    }
    #[test]
    #[ignore = "Online metadata only"]
    fn recording_metadata() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let hit = rt
            .block_on(resolve(&row("lookup", "Deep End", "Fousheé", 141)))
            .unwrap();
        println!("{} {} {}", hit.artist, hit.title, hit.duration);
        assert!(hit.duration.abs_diff(141) <= 4);
    }
    #[test]
    fn relevant_songs_only() {
        let rows = vec![
            row("1", "Deep End (Remix)", "A", 182),
            row("2", "Deep End", "B", 183),
            row("3", "Deep End", "B", 183),
            row("4", "Other", "C", 210),
            row("5", "Deep End", "D", 3700),
            row("6", "Deep End Shorts", "E", 17),
            row("7", "Deep End Karaoke", "F", 174),
        ];
        let hits = rank(rows, "deep end", 20);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].id, "2")
    }
    #[test]
    fn artist_and_title() {
        let hits = rank(
            vec![
                row("a", "Другая", "Мэйби Бэйби", 120),
                row("b", "Любимая школа", "Мэйби Бэйби", 130),
            ],
            "мейби бейби любимая школа",
            20,
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "b");
    }
}
