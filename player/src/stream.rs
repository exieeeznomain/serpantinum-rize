use regex::Regex;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct StreamService {
    client: reqwest::Client,
    cache: Arc<RwLock<HashMap<String, (String, Instant)>>>,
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
            cache: Default::default(),
        }
    }

    // Only use the bundled helper or one installed on PATH.
    async fn helper_url(id: &str) -> Option<String> {
        let local = std::env::current_exe().ok()?.with_file_name("yt-dlp");
        let bin = if local.is_file() {
            local
        } else {
            "yt-dlp".into()
        };
        for android in [true, false] {
            let mut cmd = tokio::process::Command::new(&bin);
            cmd.kill_on_drop(true).args([
                "--ignore-config",
                "--no-warnings",
                "--no-playlist",
                "--quiet",
            ]);
            if android {
                cmd.args(["--extractor-args", "youtube:player_client=android"]);
            }
            let output = cmd
                .args([
                    "-g",
                    "-f",
                    "bestaudio[ext=webm]/bestaudio[ext=m4a]/bestaudio/best",
                ])
                .arg(format!("https://www.youtube.com/watch?v={id}"))
                .output()
                .await
                .ok()?;
            if output.status.success() {
                if let Some(url) = String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .find(|u| u.starts_with("https://"))
                {
                    return Some(url.to_string());
                }
            }
        }
        None
    }

    async fn fetch_fast_innertube_stream_url(&self, clean_id: &str) -> Option<String> {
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
            "hl": crate::locale::youtube().0,
            "gl": crate::locale::youtube().1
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

        let resp =
            tokio::time::timeout(Duration::from_millis(3000), req.json(&payload).send()).await;

        if let Ok(Ok(r)) = resp {
            if let Ok(val) = r.json::<serde_json::Value>().await {
                if let Some(formats) = val["streamingData"]["adaptiveFormats"].as_array() {
                    let mut audio_formats: Vec<&serde_json::Value> = formats
                        .iter()
                        .filter(|f| {
                            f["mimeType"]
                                .as_str()
                                .map(|m| m.starts_with("audio/"))
                                .unwrap_or(false)
                                && f["url"].as_str().is_some()
                        })
                        .collect();

                    if !audio_formats.is_empty() {
                        audio_formats.sort_by(|a, b| {
                            let a_opus = a["mimeType"]
                                .as_str()
                                .map(|m| m.contains("opus"))
                                .unwrap_or(false);
                            let b_opus = b["mimeType"]
                                .as_str()
                                .map(|m| m.contains("opus"))
                                .unwrap_or(false);
                            if a_opus != b_opus {
                                return b_opus.cmp(&a_opus);
                            }
                            let a_br = a["bitrate"].as_u64().unwrap_or(0);
                            let b_br = b["bitrate"].as_u64().unwrap_or(0);
                            b_br.cmp(&a_br)
                        });

                        if let Some(best_url) = audio_formats[0]["url"].as_str() {
                            return Some(best_url.to_owned());
                        }
                    }
                }
            }
        }
        None
    }

    pub async fn resolve_youtube_stream_url(&self, video_id: &str) -> Option<String> {
        let id = video_id.trim();
        if id.is_empty() {
            return None;
        }
        let ttl = Duration::from_secs(600);
        if let Ok(cache) = self.cache.read() {
            if let Some((url, stamp)) = cache.get(id) {
                if stamp.elapsed() < ttl {
                    return Some(url.clone());
                }
            }
        }
        let url = match self.fetch_fast_innertube_stream_url(id).await {
            Some(url) if url.starts_with("https://") => url,
            _ => tokio::time::timeout(Duration::from_secs(8), Self::helper_url(id))
                .await
                .ok()??,
        };
        if let Ok(mut cache) = self.cache.write() {
            cache.retain(|_, (_, stamp)| stamp.elapsed() < ttl);
            cache.insert(id.to_string(), (url.clone(), Instant::now()));
        }
        Some(url)
    }
}
