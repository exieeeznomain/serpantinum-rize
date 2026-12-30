use axum::{
    body::Body,
    extract::Query,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use super::search::SearchService;

#[derive(Debug, Deserialize)]
pub struct StreamQuery {
    pub id: Option<String>,
    pub engine: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub q: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ResolvedStream {
    pub url: String,
    pub is_hls: bool,
    pub source: String,
}

#[derive(Debug, Serialize)]
pub struct StreamInfoResponse {
    pub success: bool,
    pub id: String,
    pub url: String,
    #[serde(rename = "streamUrl")]
    pub stream_url: String,
    #[serde(rename = "proxyUrl")]
    pub proxy_url: String,
    #[serde(rename = "isHls")]
    pub is_hls: bool,
    pub format: String,
    pub source: String,
}

#[derive(Clone)]
pub struct StreamService {
    client: reqwest::Client,
    search: SearchService,
    cache: Arc<RwLock<HashMap<String, (ResolvedStream, Instant)>>>,
    sc_client_id: Arc<RwLock<Option<(String, Instant)>>>,
}

impl StreamService {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36")
            .build()
            .unwrap_or_default();
        Self {
            client,
            search: SearchService::new(),
            cache: Arc::new(RwLock::new(HashMap::new())),
            sc_client_id: Arc::new(RwLock::new(None)),
        }
    }

    pub fn new_with_search(search: SearchService) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36")
            .build()
            .unwrap_or_default();
        Self {
            client,
            search,
            cache: Arc::new(RwLock::new(HashMap::new())),
            sc_client_id: Arc::new(RwLock::new(None)),
        }
    }

    fn find_ytdlp() -> PathBuf {
        let bin_name = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("bin").join(bin_name));
                candidates.push(dir.join(bin_name));
            }
        }
        candidates.push(PathBuf::from("bin").join(bin_name));
        candidates.push(PathBuf::from("../bin").join(bin_name));
        candidates.push(PathBuf::from("/usr/bin").join(bin_name));
        candidates.push(PathBuf::from("/usr/local/bin").join(bin_name));

        for c in candidates {
            if c.exists() {
                return c;
            }
        }
        PathBuf::from(bin_name)
    }

    fn ytdlp_command(ytdlp: &PathBuf) -> Command {
        #[allow(unused_mut)]
        let mut cmd = Command::new(ytdlp);
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd
    }

    fn get_cached(&self, key: &str, allow_hls: bool) -> Option<ResolvedStream> {
        if let Ok(c) = self.cache.read() {
            if let Some((resolved, exp)) = c.get(key) {
                if exp.elapsed() < Duration::from_secs(600) && (allow_hls || !resolved.is_hls) {
                    return Some(resolved.clone());
                }
            }
        }
        None
    }

    fn put_cached(&self, key: &str, resolved: &ResolvedStream) {
        if let Ok(mut c) = self.cache.write() {
            c.insert(key.to_string(), (resolved.clone(), Instant::now()));
        }
    }

    fn expire_cached_url(&self, key: &str, url: &str) {
        if let Ok(mut cache) = self.cache.write() {
            if cache.get(key).is_some_and(|(entry, _)| entry.url == url) {
                cache.remove(key);
            }
        }
    }

    pub async fn fetch_fast_innertube_stream_url(&self, video_id: &str) -> Option<String> {
        let clean_id = video_id.trim();
        if clean_id.is_empty() {
            return None;
        }

        if let Some(cached) = self.get_cached(clean_id, false) {
            if cached.source == "youtube" {
                return Some(cached.url);
            }
        }

        let ua = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15";
        let mut visitor_data = String::new();
        if let Ok(Ok(vr)) = tokio::time::timeout(
            Duration::from_millis(2500),
            self.client
                .get("https://www.youtube.com/sw.js_data")
                .header(reqwest::header::USER_AGENT, ua)
                .send(),
        )
        .await
        {
            if let Ok(text) = vr.text().await {
                if let Ok(re) = Regex::new(r#""(Cg[^"]{8,})""#) {
                    if let Some(cap) = re.captures(&text) {
                        visitor_data = cap[1].to_string();
                    }
                }
            }
        }

        let mut client_obj = serde_json::json!({
            "clientName": "VISIONOS",
            "clientVersion": "0.1",
            "osName": "visionOS",
            "osVersion": "1.3.21O771",
            "deviceMake": "Apple",
            "deviceModel": "RealityDevice14,1",
            "hl": "en",
            "gl": "US"
        });
        if !visitor_data.is_empty() {
            client_obj["visitorData"] = serde_json::Value::String(visitor_data.clone());
        }

        let payload = serde_json::json!({
            "videoId": clean_id,
            "context": { "client": client_obj },
            "contentCheckOk": true,
            "racyCheckOk": true
        });

        let mut req = self
            .client
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::USER_AGENT, ua)
            .header("X-YouTube-Client-Name", "101")
            .header("X-YouTube-Client-Version", "0.1")
            .header("Origin", "https://www.youtube.com");
        if !visitor_data.is_empty() {
            req = req.header("X-Goog-Visitor-Id", visitor_data);
        }

        let resp = tokio::time::timeout(Duration::from_millis(3000), req.json(&payload).send()).await;

        if let Ok(Ok(r)) = resp {
            if let Ok(val) = r.json::<serde_json::Value>().await {
                if let Some(formats) = val["streamingData"]["adaptiveFormats"].as_array() {
                    let mut audio_formats: Vec<&serde_json::Value> = formats
                        .iter()
                        .filter(|f| {
                            f["mimeType"].as_str().map(|m| m.starts_with("audio/")).unwrap_or(false)
                                && f["url"].as_str().is_some()
                        })
                        .collect();

                    if !audio_formats.is_empty() {
                        audio_formats.sort_by(|a, b| {
                            let a_opus = a["mimeType"].as_str().map(|m| m.contains("opus")).unwrap_or(false);
                            let b_opus = b["mimeType"].as_str().map(|m| m.contains("opus")).unwrap_or(false);
                            if a_opus != b_opus {
                                return b_opus.cmp(&a_opus);
                            }
                            let a_br = a["bitrate"].as_u64().unwrap_or(0);
                            let b_br = b["bitrate"].as_u64().unwrap_or(0);
                            b_br.cmp(&a_br)
                        });

                        if let Some(best_url) = audio_formats[0]["url"].as_str() {
                            let res_url = best_url.to_string();
                            self.put_cached(
                                clean_id,
                                &ResolvedStream {
                                    url: res_url.clone(),
                                    is_hls: false,
                                    source: "youtube".to_string(),
                                },
                            );
                            return Some(res_url);
                        }
                    }
                }
            }
        }

        None
    }

    pub async fn resolve_youtube_stream_url(&self, video_id: &str) -> Option<String> {
        let clean_id = video_id.trim();
        if clean_id.is_empty() {
            return None;
        }

        if let Some(cached) = self.get_cached(clean_id, false) {
            if cached.source == "youtube" {
                return Some(cached.url);
            }
        }

        if let Some(fast_url) = self.fetch_fast_innertube_stream_url(clean_id).await {
            return Some(fast_url);
        }

        let id_owned = clean_id.to_string();
        let ytdlp_fut = tokio::task::spawn_blocking(move || {
            let ytdlp = Self::find_ytdlp();
            let target_url = format!("https://www.youtube.com/watch?v={}", id_owned);

            let output = Self::ytdlp_command(&ytdlp)
                .args([
                    "--no-check-certificates",
                    "--no-warnings",
                    "--no-playlist",
                    "--quiet",
                    "--extractor-args",
                    "youtube:player_client=android",
                    "-g",
                    "-f",
                    "bestaudio[ext=webm]/bestaudio[ext=m4a]/bestaudio/best",
                    &target_url,
                ])
                .output()
                .ok()?;

            if output.status.success() {
                let out = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if let Some(first_url) = out.lines().next() {
                    if first_url.starts_with("http") {
                        return Some(first_url.to_string());
                    }
                }
            }

            let fallback_output = Self::ytdlp_command(&ytdlp)
                .args(["-g", "-f", "bestaudio[ext=webm]/bestaudio[ext=m4a]/bestaudio/best", "--no-warnings", &target_url])
                .output()
                .ok()?;

            if fallback_output.status.success() {
                let out = String::from_utf8_lossy(&fallback_output.stdout).trim().to_string();
                if let Some(first_url) = out.lines().next() {
                    if first_url.starts_with("http") {
                        return Some(first_url.to_string());
                    }
                }
            }

            None
        });

        let resolved = tokio::time::timeout(Duration::from_secs(8), ytdlp_fut)
            .await
            .ok()
            .and_then(|r| r.ok())
            .flatten();

        if let Some(url) = resolved {
            self.put_cached(
                clean_id,
                &ResolvedStream {
                    url: url.clone(),
                    is_hls: false,
                    source: "youtube".to_string(),
                },
            );
            return Some(url);
        }

        None
    }

    pub async fn get_soundcloud_client_id(&self) -> Option<String> {
        if let Ok(guard) = self.sc_client_id.read() {
            if let Some((cid, ts)) = guard.as_ref() {
                if ts.elapsed() < Duration::from_secs(21600) {
                    return Some(cid.clone());
                }
            }
        }

        let html = tokio::time::timeout(
            Duration::from_secs(5),
            self.client.get("https://soundcloud.com").send(),
        )
        .await
        .ok()?
        .ok()?
        .text()
        .await
        .ok()?;

        let script_re = Regex::new(r#"https://a-v2\.sndcdn\.com/assets/[^"]+\.js"#).ok()?;
        let cid_re = Regex::new(r#"client_id:"([a-zA-Z0-9]{32})""#).ok()?;
        let scripts: Vec<String> = script_re
            .find_iter(&html)
            .map(|m| m.as_str().to_string())
            .collect();

        for script_url in scripts.iter().rev().take(8) {
            let js_res = tokio::time::timeout(
                Duration::from_secs(4),
                self.client.get(script_url).send(),
            )
            .await;
            if let Ok(Ok(resp)) = js_res {
                if let Ok(js) = resp.text().await {
                    if let Some(caps) = cid_re.captures(&js) {
                        if let Some(m) = caps.get(1) {
                            let cid = m.as_str().to_string();
                            if let Ok(mut guard) = self.sc_client_id.write() {
                                *guard = Some((cid.clone(), Instant::now()));
                            }
                            return Some(cid);
                        }
                    }
                }
            }
        }

        None
    }

    async fn resolve_soundcloud_transcoding(
        &self,
        track: &serde_json::Value,
        client_id: &str,
        allow_hls: bool,
    ) -> Option<ResolvedStream> {
        let trans = track["media"]["transcodings"].as_array()?;
        let auth = track["track_authorization"].as_str().unwrap_or("");

        let mut candidates: Vec<(u8, bool, String)> = Vec::new();
        for t in trans {
            let protocol = t["format"]["protocol"].as_str().unwrap_or("");
            let mime = t["format"]["mime_type"].as_str().unwrap_or("");
            let stream_url = match t["url"].as_str() {
                Some(u) if !u.is_empty() => u.to_string(),
                _ => continue,
            };
            if protocol == "progressive" {
                candidates.push((0, false, stream_url));
            } else if protocol == "hls" && allow_hls {
                let prio = if mime.contains("mp4") { 1 } else { 2 };
                candidates.push((prio, true, stream_url));
            }
        }
        candidates.sort_by_key(|c| c.0);

        for (_prio, is_hls, stream_url) in candidates {
            let sep = if stream_url.contains('?') { '&' } else { '?' };
            let mut full_url = format!(
                "{}{}client_id={}",
                stream_url,
                sep,
                urlencoding::encode(client_id)
            );
            if !auth.is_empty() {
                full_url.push_str("&track_authorization=");
                full_url.push_str(&urlencoding::encode(auth));
            }

            let sub_res = tokio::time::timeout(
                Duration::from_secs(4),
                self.client.get(&full_url).send(),
            )
            .await;

            if let Ok(Ok(resp)) = sub_res {
                if resp.status().is_success() {
                    if let Ok(sub_val) = resp.json::<serde_json::Value>().await {
                        if let Some(final_url) = sub_val["url"].as_str() {
                            if !final_url.is_empty() {
                                return Some(ResolvedStream {
                                    url: final_url.to_string(),
                                    is_hls,
                                    source: "soundcloud".to_string(),
                                });
                            }
                        }
                    }
                }
            }
        }

        None
    }

    pub async fn resolve_soundcloud_stream_url(
        &self,
        sc_id: &str,
        allow_hls: bool,
    ) -> Option<ResolvedStream> {
        let numeric_id = sc_id.trim_start_matches("sc_");
        let client_id = self.get_soundcloud_client_id().await?;
        let meta_url = format!(
            "https://api-v2.soundcloud.com/tracks/{}?client_id={}",
            urlencoding::encode(numeric_id),
            urlencoding::encode(&client_id)
        );

        let resp = tokio::time::timeout(
            Duration::from_secs(5),
            self.client.get(&meta_url).send(),
        )
        .await
        .ok()?
        .ok()?;
        let val: serde_json::Value = resp.json().await.ok()?;
        self.resolve_soundcloud_transcoding(&val, &client_id, allow_hls).await
    }

    pub async fn resolve_soundcloud_by_query(
        &self,
        query: &str,
        allow_hls: bool,
    ) -> Option<ResolvedStream> {
        let clean_q = query.trim();
        if clean_q.is_empty() {
            return None;
        }
        let client_id = self.get_soundcloud_client_id().await?;
        let search_url = format!(
            "https://api-v2.soundcloud.com/search/tracks?q={}&limit=8&client_id={}",
            urlencoding::encode(clean_q),
            urlencoding::encode(&client_id)
        );

        let resp = tokio::time::timeout(
            Duration::from_secs(5),
            self.client.get(&search_url).send(),
        )
        .await
        .ok()?
        .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let val: serde_json::Value = resp.json().await.ok()?;
        let list = val["collection"].as_array()?;

        let q_lower = clean_q.to_lowercase();
        let mod_keywords = [
            "speed up", "sped up", "slowed", "reverb", "nightcore", "8d",
            "bass boost", "mashup", "remix", "instrumental", "karaoke",
        ];
        let query_wants_mod = mod_keywords.iter().any(|kw| q_lower.contains(kw));
        let query_words: Vec<&str> = q_lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= 3)
            .collect();

        let mut ranked: Vec<(u8, &serde_json::Value)> = Vec::new();
        for t in list {
            if t["policy"].as_str() == Some("SNIP") {
                continue;
            }
            if t["duration"].as_u64().unwrap_or(0) <= 40_000 {
                continue;
            }
            let t_title = t["title"].as_str().unwrap_or("").to_lowercase();
            let t_user = t["user"]["username"].as_str().unwrap_or("").to_lowercase();
            let hay = format!("{} {}", t_title, t_user);
            if !query_words.is_empty() && !query_words.iter().any(|w| hay.contains(w)) {
                continue;
            }
            let is_mod = !query_wants_mod && mod_keywords.iter().any(|kw| t_title.contains(kw));
            ranked.push((if is_mod { 1 } else { 0 }, t));
        }
        ranked.sort_by_key(|r| r.0);

        for (_rank, track) in ranked {
            if let Some(resolved) = self.resolve_soundcloud_transcoding(track, &client_id, allow_hls).await {
                return Some(resolved);
            }
        }

        None
    }

    pub async fn resolve_audius_by_query(&self, query: &str) -> Option<ResolvedStream> {
        let clean_q = query.trim();
        if clean_q.is_empty() {
            return None;
        }
        let url = format!(
            "https://api.audius.co/v1/tracks/search?query={}&limit=5&app_name=RIZE",
            urlencoding::encode(clean_q)
        );
        let resp = tokio::time::timeout(Duration::from_secs(5), self.client.get(&url).send())
            .await
            .ok()?
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let val: serde_json::Value = resp.json().await.ok()?;
        let data = val["data"].as_array()?;

        let q_lower = clean_q.to_lowercase();
        let query_words: Vec<&str> = q_lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= 3)
            .collect();

        for item in data {
            let tid = match item["id"].as_str() {
                Some(id) if !id.is_empty() => id,
                _ => continue,
            };
            let title = item["title"].as_str().unwrap_or("").to_lowercase();
            let user_name = item["user"]["name"].as_str().unwrap_or("").to_lowercase();
            let handle = item["user"]["handle"].as_str().unwrap_or("").to_lowercase();
            let hay = format!("{} {} {}", title, user_name, handle);
            if !query_words.is_empty() && !query_words.iter().any(|w| hay.contains(w)) {
                continue;
            }
            return Some(ResolvedStream {
                url: format!(
                    "https://api.audius.co/v1/tracks/{}/stream?app_name=RIZE",
                    urlencoding::encode(tid)
                ),
                is_hls: false,
                source: "audius".to_string(),
            });
        }
        None
    }

    async fn fetch_deezer_track_meta(&self, raw_id: &str) -> (String, Option<String>) {
        let track_url = format!("https://api.deezer.com/track/{}", urlencoding::encode(raw_id));
        if let Ok(Ok(res)) = tokio::time::timeout(Duration::from_secs(5), self.client.get(&track_url).send()).await {
            if let Ok(val) = res.json::<serde_json::Value>().await {
                let t = val["title"].as_str().unwrap_or("");
                let a = val["artist"]["name"].as_str().unwrap_or("");
                let preview = val["preview"]
                    .as_str()
                    .filter(|p| !p.is_empty())
                    .map(|p| p.to_string());
                return (format!("{} {}", a, t).trim().to_string(), preview);
            }
        }
        (String::new(), None)
    }

    pub async fn resolve_deezer_stream(
        &self,
        dz_id: &str,
        artist: &str,
        title: &str,
    ) -> Option<String> {
        let resolved = self.resolve_track_stream(dz_id, artist, title, "", false).await?;
        Some(resolved.url)
    }

    pub async fn resolve_track_stream(
        &self,
        id: &str,
        artist: &str,
        title: &str,
        fallback_q: &str,
        allow_hls: bool,
    ) -> Option<ResolvedStream> {
        let clean_id = id.trim();
        if clean_id.is_empty() {
            return None;
        }

        if let Some(cached) = self.get_cached(clean_id, allow_hls) {
            return Some(cached);
        }

        let mut q = format!("{} {}", artist, title).trim().to_string();
        if q.is_empty() {
            q = fallback_q.trim().to_string();
        }

        let resolved = if clean_id.starts_with("sc_") {
            self.resolve_soundcloud_stream_url(clean_id, allow_hls).await
        } else if clean_id.starts_with("dz_") {
            let raw_id = clean_id.trim_start_matches("dz_");
            let mut preview_url: Option<String> = None;
            if q.is_empty() {
                let (fetched_q, prev) = self.fetch_deezer_track_meta(raw_id).await;
                q = fetched_q;
                preview_url = prev;
            }

            let mut found = if !q.is_empty() {
                self.resolve_soundcloud_by_query(&q, allow_hls).await
            } else {
                None
            };

            if found.is_none() && !q.is_empty() {
                let yt_results = self.search.search_youtube(&q, 1).await;
                if let Some(first) = yt_results.first() {
                    if let Some(yt_url) = self.resolve_youtube_stream_url(&first.id).await {
                        found = Some(ResolvedStream {
                            url: yt_url,
                            is_hls: false,
                            source: "youtube".to_string(),
                        });
                    }
                }
            }

            if found.is_none() && !q.is_empty() {
                found = self.resolve_audius_by_query(&q).await;
            }

            if found.is_none() {
                if preview_url.is_none() {
                    let (_, prev) = self.fetch_deezer_track_meta(raw_id).await;
                    preview_url = prev;
                }
                if let Some(prev) = preview_url {
                    found = Some(ResolvedStream {
                        url: prev,
                        is_hls: false,
                        source: "deezer-preview".to_string(),
                    });
                }
            }
            found
        } else {
            let mut found = self.resolve_youtube_stream_url(clean_id).await.map(|u| ResolvedStream {
                url: u,
                is_hls: false,
                source: "youtube".to_string(),
            });

            if found.is_none() && !q.is_empty() {
                let yt_results = self.search.search_youtube(&q, 1).await;
                if let Some(first) = yt_results.first() {
                    if first.id != clean_id {
                        if let Some(yt_url) = self.resolve_youtube_stream_url(&first.id).await {
                            found = Some(ResolvedStream {
                                url: yt_url,
                                is_hls: false,
                                source: "youtube".to_string(),
                            });
                        }
                    }
                }
            }

            if found.is_none() && !q.is_empty() {
                found = self.resolve_soundcloud_by_query(&q, allow_hls).await;
            }

            if found.is_none() && !q.is_empty() {
                found = self.resolve_audius_by_query(&q).await;
            }

            found
        };

        if let Some(ref res) = resolved {
            self.put_cached(clean_id, res);
        }

        resolved
    }

    pub fn generate_demo_wav(duration_secs: u32, freq: f32) -> Vec<u8> {
        let sample_rate = 22050u32;
        let num_samples = sample_rate * duration_secs;
        let data_size = num_samples * 2;
        let mut wav = Vec::with_capacity((44 + data_size) as usize);

        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_size).to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_size.to_le_bytes());

        for i in 0..num_samples {
            let t = i as f32 / sample_rate as f32;
            let envelope = (t * 2.0).min(1.0) * ((duration_secs as f32 - t) * 0.5).clamp(0.0, 1.0);
            let sample = (envelope * (t * freq * 2.0 * std::f32::consts::PI).sin() * 12000.0) as i16;
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        wav
    }

    pub async fn proxy_stream(&self, target_url: &str, range_header: Option<&str>) -> Response {
        let mut req = self.client.get(target_url);
        if let Some(r) = range_header {
            req = req.header(header::RANGE, r);
        }
        req = req.header(
            header::USER_AGENT,
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36",
        );

        let upstream = match tokio::time::timeout(Duration::from_secs(12), req.send()).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                eprintln!("[Stream Proxy] Failed upstream request: {}", e);
                return (StatusCode::BAD_GATEWAY, "Failed to connect to audio upstream").into_response();
            }
            Err(_) => return (StatusCode::GATEWAY_TIMEOUT, "Audio upstream timed out").into_response(),
        };

        let status = upstream.status();
        let mut resp = Response::builder().status(status);

        if let Some(ct) = upstream.headers().get(header::CONTENT_TYPE) {
            resp = resp.header(header::CONTENT_TYPE, ct);
        } else {
            resp = resp.header(header::CONTENT_TYPE, "audio/webm");
        }

        if let Some(cr) = upstream.headers().get(header::CONTENT_RANGE) {
            resp = resp.header(header::CONTENT_RANGE, cr);
        }
        if let Some(cl) = upstream.headers().get(header::CONTENT_LENGTH) {
            resp = resp.header(header::CONTENT_LENGTH, cl);
        }

        resp = resp.header(header::ACCEPT_RANGES, "bytes");
        resp = resp.header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");

        let body = Body::from_stream(upstream.bytes_stream());
        resp.body(body)
            .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Stream construction error").into_response())
    }
}

pub async fn handle_stream(
    axum::extract::State(service): axum::extract::State<StreamService>,
    headers: HeaderMap,
    Query(q): Query<StreamQuery>,
) -> Response {
    let id = q.id.as_deref().unwrap_or("").trim();
    if id.is_empty() {
        return (StatusCode::BAD_REQUEST, "Missing track id").into_response();
    }

    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let artist = q.artist.as_deref().unwrap_or("");
    let title = q.title.as_deref().unwrap_or("");
    let fallback_q = q.q.as_deref().unwrap_or("");

    if id.starts_with("demo-") {
        let wav_bytes = StreamService::generate_demo_wav(26, 220.0);
        return (
            [
                (header::CONTENT_TYPE, "audio/wav"),
                (header::ACCEPT_RANGES, "bytes"),
                (header::CACHE_CONTROL, "public, max-age=3600"),
            ],
            wav_bytes,
        )
            .into_response();
    }

    if let Some(resolved) = service
        .resolve_track_stream(id, artist, title, fallback_q, false)
        .await
    {
        let response = service.proxy_stream(&resolved.url, range).await;
        if !matches!(response.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::GONE) {
            return response;
        }

        service.expire_cached_url(id, &resolved.url);
        if let Some(fresh) = service.resolve_track_stream(id, artist, title, fallback_q, false).await {
            if fresh.url != resolved.url {
                return service.proxy_stream(&fresh.url, range).await;
            }
        }
        return response;
    }

    (StatusCode::NOT_FOUND, "Failed to resolve stream").into_response()
}

pub async fn handle_stream_info(
    axum::extract::State(service): axum::extract::State<StreamService>,
    Query(q): Query<StreamQuery>,
) -> Response {
    let id = q.id.as_deref().unwrap_or("").trim();
    if id.is_empty() {
        return (StatusCode::BAD_REQUEST, "Missing track id").into_response();
    }

    let artist = q.artist.as_deref().unwrap_or("");
    let title = q.title.as_deref().unwrap_or("");
    let fallback_q = q.q.as_deref().unwrap_or("");

    let proxy = format!(
        "/api/stream?id={}&title={}&artist={}",
        urlencoding::encode(id),
        urlencoding::encode(title),
        urlencoding::encode(artist)
    );

    match service
        .resolve_track_stream(id, artist, title, fallback_q, true)
        .await
    {
        Some(resolved) => {
            if resolved.is_hls {
                axum::response::Json(StreamInfoResponse {
                    success: true,
                    id: id.to_string(),
                    url: resolved.url.clone(),
                    stream_url: resolved.url,
                    proxy_url: String::new(),
                    is_hls: true,
                    format: "hls".to_string(),
                    source: resolved.source,
                })
                .into_response()
            } else {
                axum::response::Json(StreamInfoResponse {
                    success: true,
                    id: id.to_string(),
                    url: proxy.clone(),
                    stream_url: resolved.url,
                    proxy_url: proxy,
                    is_hls: false,
                    format: "audio".to_string(),
                    source: resolved.source,
                })
                .into_response()
            }
        }
        None => (StatusCode::NOT_FOUND, "Failed to resolve stream info").into_response(),
    }
}

#[derive(Debug, Serialize)]
pub struct EngineStatusResponse {
    #[serde(rename = "hasAudius")]
    pub has_audius: bool,
    #[serde(rename = "activeEngine")]
    pub active_engine: String,
    pub badge: String,
    pub bitrate: u32,
    pub message: String,
}

pub async fn handle_engine_status() -> axum::response::Json<EngineStatusResponse> {
    axum::response::Json(EngineStatusResponse {
        has_audius: false,
        active_engine: "ytdlp-hq".to_string(),
        badge: "OPUS HQ 256K".to_string(),
        bitrate: 256,
        message: "Аудио-движок: yt-dlp Opus HQ (256 kbps)".to_string(),
    })
}

#[derive(Debug, Serialize)]
pub struct AudioOutputInfoResponse {
    pub name: String,
    #[serde(rename = "isBluetooth")]
    pub is_bluetooth: bool,
    pub battery: Option<u32>,
}

pub async fn handle_audio_output_info() -> axum::response::Json<AudioOutputInfoResponse> {
    axum::response::Json(AudioOutputInfoResponse {
        name: "Системный вывод".to_string(),
        is_bluetooth: false,
        battery: None,
    })
}

#[derive(Debug, Deserialize)]
pub struct LocalMediaQuery {
    pub file: Option<String>,
    pub path: Option<String>,
}

pub async fn handle_local_media(Query(q): Query<LocalMediaQuery>) -> Response {
    let raw = q.file.or(q.path).unwrap_or_default();
    let mut file_path = raw.trim().to_string();
    if file_path.starts_with("file://") {
        file_path = file_path.trim_start_matches("file://").to_string();
    }
    if file_path.is_empty() {
        return (StatusCode::BAD_REQUEST, "Missing file path").into_response();
    }
    let p = std::path::Path::new(&file_path);
    if !p.exists() || !p.is_file() {
        return (StatusCode::NOT_FOUND, "File not found").into_response();
    }

    match tokio::fs::read(p).await {
        Ok(bytes) => {
            let mime = match p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase()
                .as_str()
            {
                "jpg" | "jpeg" => "image/jpeg",
                "png" => "image/png",
                "webp" => "image/webp",
                "gif" => "image/gif",
                "mp3" => "audio/mpeg",
                "flac" => "audio/flac",
                "wav" => "audio/wav",
                "mp4" => "video/mp4",
                "webm" => "video/webm",
                _ => "application/octet-stream",
            };
            (
                [
                    (header::CONTENT_TYPE, mime),
                    (header::CACHE_CONTROL, "no-cache, must-revalidate"),
                ],
                bytes,
            )
                .into_response()
        }
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to read file").into_response(),
    }
}
