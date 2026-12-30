use eframe::egui::{self, ColorImage, TextureHandle};
use std::{
    collections::VecDeque,
    sync::{mpsc, Arc},
    time::Duration,
};

type Loaded = (String, Option<ColorImage>);
struct Cover {
    image: TextureHandle,
    blur: TextureHandle,
}
pub struct Art {
    entries: VecDeque<(String, Option<Cover>)>,
    http: reqwest::Client,
    slots: Arc<tokio::sync::Semaphore>,
    tx: mpsc::Sender<Loaded>,
    rx: mpsc::Receiver<Loaded>,
}
impl Art {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            entries: VecDeque::new(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(7))
                .build()
                .unwrap(),
            slots: Arc::new(tokio::sync::Semaphore::new(3)),
            tx,
            rx,
        }
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((url, image)) = self.rx.try_recv() {
            if let Some((_, slot)) = self.entries.iter_mut().find(|(k, _)| *k == url) {
                *slot = image.map(|img| {
                    let pixels = img.pixels.iter().flat_map(|p| p.to_array()).collect();
                    let raw =
                        image::RgbaImage::from_raw(img.width() as u32, img.height() as u32, pixels)
                            .unwrap();
                    let tiny = image::imageops::resize(
                        &raw,
                        10,
                        10,
                        image::imageops::FilterType::Triangle,
                    );
                    let soft = image::imageops::blur(&tiny, 1.4);
                    let blur = ColorImage::from_rgba_unmultiplied([10, 10], soft.as_raw());
                    Cover {
                        image: ctx.load_texture(url, img, egui::TextureOptions::LINEAR),
                        blur: ctx.load_texture("backdrop", blur, egui::TextureOptions::LINEAR),
                    }
                });
            }
        }
    }
    pub fn blur(&self, url: &str) -> Option<egui::TextureId> {
        self.entries
            .iter()
            .find(|(name, _)| name == url)?
            .1
            .as_ref()
            .map(|v| v.blur.id())
    }
    pub fn large(
        &mut self,
        ctx: &egui::Context,
        rt: &tokio::runtime::Runtime,
        url: &str,
    ) -> Option<egui::TextureId> {
        // Keep the list thumbnail visible until the higher resolution artwork arrives.
        let large = if url.starts_with("https://yt3.googleusercontent.com/")
            || url.starts_with("https://lh3.googleusercontent.com/")
        {
            url.replace("=w120-h120", "=w400-h400")
        } else {
            url.replace("/250x250-", "/500x500-")
        };
        self.texture(ctx, rt, &large, 400)
            .or_else(|| self.get(ctx, rt, url))
    }
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        rt: &tokio::runtime::Runtime,
        url: &str,
    ) -> Option<egui::TextureId> {
        self.texture(ctx, rt, url, 96)
    }
    fn texture(
        &mut self,
        ctx: &egui::Context,
        rt: &tokio::runtime::Runtime,
        url: &str,
        size: u32,
    ) -> Option<egui::TextureId> {
        if !url.starts_with("https://") {
            return None;
        }
        let key = if size == 96 {
            url.to_owned()
        } else {
            format!("large:{url}")
        };
        if let Some(i) = self.entries.iter().position(|(k, _)| *k == key) {
            let entry = self.entries.remove(i).unwrap();
            let id = entry.1.as_ref().map(|v| v.image.id());
            self.entries.push_front(entry);
            return id;
        }
        if size > 96 {
            // Only the active song needs a full-size texture.
            self.entries.retain(|(k, _)| !k.starts_with("large:"));
        }
        self.entries.truncate(39);
        self.entries.push_front((key.clone(), None));
        let (client, url, ctx, tx, slots) = (
            self.http.clone(),
            url.to_owned(),
            ctx.clone(),
            self.tx.clone(),
            self.slots.clone(),
        );
        rt.spawn(async move {
            let Ok(_permit) = slots.acquire().await else {
                return;
            };
            let image = fetch(&client, &url, size).await;
            let _ = tx.send((key, image));
            ctx.request_repaint();
        });
        None
    }
}
async fn fetch(client: &reqwest::Client, url: &str, size: u32) -> Option<ColorImage> {
    let mut res = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await.ok()? {
        if chunk.len() + bytes.len() > 2_000_000 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        reader.limits(limits);
        let img = reader.decode().ok()?;
        // YouTube HQ thumbnails include letterboxing above and below the 16:9 frame.
        let side = if img.width() * 3 == img.height() * 4 {
            img.width() * 9 / 16
        } else {
            img.width().min(img.height())
        };
        let square = img
            .crop_imm(
                (img.width() - side) / 2,
                (img.height() - side) / 2,
                side,
                side,
            )
            .thumbnail(size, size)
            .to_rgba8();
        Some(ColorImage::from_rgba_unmultiplied(
            [square.width() as usize, square.height() as usize],
            square.as_raw(),
        ))
    })
    .await
    .ok()?
}
