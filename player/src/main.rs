mod catalog;
mod layer;
mod locale;
const WINDOW: [f32; 2] = [384., 384.];
mod art;
mod icon;
#[allow(dead_code)]
mod import;
mod imports;
mod theme;
mod view;
use media::Action;
mod media;
#[allow(dead_code)]
mod search;
#[allow(dead_code)]
mod stream;
use eframe::egui;
use search::{SearchService, SearchTrack as Track};
use std::{collections::BTreeMap, fs, io, path::PathBuf, process::Command, sync::mpsc};
type Lists = BTreeMap<String, Vec<Track>>;
struct Panel {
    controls: view::Controls,
    search_job: Option<tokio::task::JoinHandle<()>>,
    request: u64,
    logo: egui::TextureHandle,
    importing: bool,
    import_text: String,
    import_job: Option<mpsc::Receiver<imports::Imported>>,
    preview: Vec<(String, Vec<Track>)>,
    path: PathBuf,
    lists: Lists,
    selected: String,
    new_name: String,
    library: bool,
    opened: bool,
    query: String,
    results: Vec<Track>,
    focus: bool,
    searching: bool,
    creating: bool,
    choosing: bool,
    pending: Option<Track>,
    startup: bool,
    status: String,
    shell: theme::Shell,
    covers: Vec<(String, mpsc::Receiver<String>)>,
    attempted: std::collections::HashSet<String>,
    art: art::Art,
    state: media::State,
    commands: tokio::sync::mpsc::UnboundedSender<Action>,
    events: mpsc::Receiver<media::State>,
    tx: mpsc::Sender<(u64, Vec<Track>)>,
    rx: mpsc::Receiver<(u64, Vec<Track>)>,
    runtime: tokio::runtime::Runtime,
    search: SearchService,
}

fn load(path: &std::path::Path) -> io::Result<Lists> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Lists::new()),
        Err(e) => Err(e),
    }
}
fn save(path: &std::path::Path, lists: &Lists) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(lists)?)?;
    fs::rename(tmp, path)
}

impl Panel {
    fn request_cover(&mut self, ctx: &egui::Context, track: &Track) {
        if track.platform != "lookup"
            || !track.cover.is_empty()
            || self.covers.len() >= 2
            || !self.attempted.insert(track.id.clone())
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.covers.push((track.id.clone(), rx));
        let (track, ctx) = (track.clone(), ctx.clone());
        self.runtime.spawn(async move {
            let cover = catalog::resolve(&track)
                .await
                .map(|hit| hit.cover)
                .unwrap_or_default();
            let _ = tx.send(cover);
            ctx.request_repaint();
        });
    }

    fn commit(&mut self, lists: Lists) -> bool {
        match save(&self.path, &lists) {
            Ok(()) => {
                self.lists = lists;
                true
            }
            Err(e) => {
                self.status = format!("{}: {e}", locale::tr("Ошибка записи"));
                false
            }
        }
    }
    fn find(&mut self, ctx: egui::Context, debounce: bool) {
        if let Some(job) = self.search_job.take() {
            job.abort()
        }
        self.request += 1;
        let id = self.request;
        let q = self.query.split_whitespace().collect::<Vec<_>>().join(" ");
        self.results.clear();
        self.status.clear();
        self.searching = !q.is_empty() && (!debounce || q.chars().count() >= 2);
        if !self.searching {
            return;
        }
        let tx = self.tx.clone();
        let service = self.search.clone();
        self.search_job = Some(self.runtime.spawn(async move {
            if debounce {
                tokio::time::sleep(std::time::Duration::from_millis(420)).await;
            }
            let tracks = catalog::search(&service, &q, 20).await;
            let _ = tx.send((id, tracks));
            ctx.request_repaint();
        }));
    }
    fn change(&mut self, t: Track, remove: bool) {
        let mut next = self.lists.clone();
        let list = next.get_mut(&self.selected).unwrap();
        if remove {
            list.retain(|x| x.id != t.id)
        } else if !list.iter().any(|x| x.id == t.id) {
            list.push(t)
        }
        if self.commit(next) {
            self.status.clear()
        }
    }
    fn start_import(&mut self, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.import_job = Some(rx);
        self.status.clear();
        let input = self.import_text.clone();
        self.runtime.spawn(async move {
            let result = imports::read(input).await;
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(job) = &self.import_job {
            match job.try_recv() {
                Ok(result) => {
                    self.import_job = None;
                    match result {
                        Ok(batches) => self.preview = batches,
                        Err(e) => self.status = e,
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.import_job = None;
                    self.status = "Ошибка импорта".into()
                }
                _ => (),
            }
        }
        let mut found = Vec::new();
        self.covers.retain(|(id, rx)| match rx.try_recv() {
            Ok(url) => {
                found.push((id.clone(), url));
                false
            }
            Err(mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        self.art.poll(ctx);
        if self.startup {
            self.startup = false;
            self.find(ctx.clone(), false)
        }
        while let Ok((id, rows)) = self.rx.try_recv() {
            if id != self.request {
                continue;
            }
            self.searching = false;
            self.results = rows;
            if self.results.is_empty() && !self.library {
                self.status = "Ничего не найдено или поиск недоступен".into()
            }
        }
        while let Ok(state) = self.events.try_recv() {
            if let Some(t) = &state.track {
                if t.platform == "lookup" && !t.cover.is_empty() {
                    found.push((t.id.clone(), t.cover.clone()));
                }
            }
            self.controls.sync(ctx, &state);
            self.state = state;
        }
        let mut changed = false;
        for (id, url) in found {
            if !url.starts_with("https://") {
                continue;
            }
            for t in self.lists.values_mut().flatten() {
                if t.id == id && t.cover.is_empty() {
                    t.cover.clone_from(&url);
                    t.thumbnail.clone_from(&url);
                    changed = true;
                }
            }
        }
        if changed {
            if let Err(e) = save(&self.path, &self.lists) {
                self.status = format!("{}: {e}", locale::tr("Ошибка записи"));
            }
        }
    }
}
fn toggle_widget() -> bool {
    let Ok(output) = Command::new("niri")
        .args(["msg", "-j", "focused-output"])
        .output()
    else {
        return false;
    };
    let Ok(display) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return false;
    };
    let Some(name) = display["name"].as_str() else {
        return false;
    };
    ["toggleBar", "toggleDock"].iter().any(|method| {
        Command::new("serpantinum")
            .args(["plugin", "ipc", "exieeez.rize", method, name])
            .output()
            .is_ok_and(|result| result.status.success() && result.stdout.trim_ascii() == b"ok")
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("--player") {
        return media::run();
    }
    // Desktop launchers should use the same shell anchor and low-memory renderer.
    if std::env::args().len() == 1 && toggle_widget() {
        return Ok(());
    }
    let dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap()).join(".local/share"))
        .join("votify-dock");
    fs::create_dir_all(&dir)?;
    let lock = fs::File::create(dir.join("player.lock"))?;
    if let Err(e) = fs2::FileExt::try_lock_exclusive(&lock) {
        if e.kind() != io::ErrorKind::WouldBlock {
            return Err(e.into());
        }
        if let Ok(output) = Command::new("niri")
            .args(["msg", "--json", "windows"])
            .output()
        {
            let windows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout)?;
            if let Some(w) = windows.iter().find(|w| w["app_id"] == "votify-dock") {
                Command::new("niri")
                    .args([
                        "msg",
                        "action",
                        "focus-window",
                        "--id",
                        &w["id"].to_string(),
                    ])
                    .status()?;
            }
        }
        return Ok(());
    }
    let path = dir.join("playlists.json");
    let mut lists = load(&path)?;
    let selected = "Избранное".to_string();
    lists.entry(selected.clone()).or_default();
    let (tx, rx) = mpsc::channel();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let search = SearchService::new();
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [flag, url] = args.as_slice() {
        if flag == "--import" {
            let batches = runtime.block_on(imports::read(url.clone()))?;
            let name = imports::merge(&mut lists, batches);
            save(&path, &lists)?;
            println!("{} — {}", name, lists[&name].len());
            return Ok(());
        }
    }
    let popup = args.len() == 5 && args[0] == "--popup";
    let query = if popup {
        match args[4].as_str() {
            "playing" => "--now-playing".to_string(),
            "library" => "--library".to_string(),
            _ => String::new(),
        }
    } else {
        args.join(" ")
    };
    let now_playing = query == "--now-playing";
    let query = if now_playing {
        "--library".into()
    } else {
        query
    };
    let create = move |ctx: &egui::Context| {
        theme::fonts(ctx);
        let (state_tx, events) = mpsc::channel();
        let commands = media::client(&runtime, ctx.clone(), state_tx);

        let logo = icon::render();
        let logo = ctx.load_texture(
            "votify",
            egui::ColorImage::from_rgba_unmultiplied([96, 96], logo.as_raw()),
            egui::TextureOptions::LINEAR,
        );
        Panel {
            controls: view::Controls::new(now_playing),
            search_job: None,
            request: 0,
            logo,
            importing: false,
            import_text: String::new(),
            preview: vec![],
            import_job: None,
            path,
            lists,
            selected,
            tx,
            rx,
            runtime,
            search,
            commands,
            events,
            state: media::State::default(),
            shell: theme::Shell::new(),
            covers: vec![],
            attempted: Default::default(),
            art: art::Art::new(),
            opened: false,
            library: query == "--library",
            startup: !query.is_empty() && query != "--library",
            query: if query == "--library" {
                String::new()
            } else {
                query
            },
            results: vec![],
            focus: true,
            searching: false,
            creating: false,
            choosing: false,
            pending: None,
            status: String::new(),

            new_name: String::new(),
        }
    };
    if popup {
        return layer::run(create, &args[1], args[2].parse()?, args[3].parse()?);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("votify-dock")
            .with_transparent(true)
            .with_inner_size(WINDOW)
            .with_min_inner_size(WINDOW)
            .with_max_inner_size(WINDOW)
            .with_resizable(false)
            .with_decorations(false),
        multisampling: 0,
        ..Default::default()
    };
    eframe::run_native(
        "RIZE",
        options,
        Box::new(move |cc| Ok(Box::new(create(&cc.egui_ctx)))),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playlist_round_trip() {
        let path = std::env::temp_dir().join(format!("votify-test-{}.json", std::process::id()));
        let mut lists = Lists::new();
        lists.insert("Тест".into(), SearchService::new().get_demo_catalog(1));
        save(&path, &lists).unwrap();
        assert_eq!(load(&path).unwrap()["Тест"][0].id, lists["Тест"][0].id);
        fs::write(&path, "broken").unwrap();
        assert!(load(&path).is_err());
        fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "Requires online metadata search"]
    fn search_metadata() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let hits = rt.block_on(catalog::search(&SearchService::new(), "deep end", 10));
        assert!(hits.iter().all(|t| (30..=900).contains(&t.duration)));
        assert!(hits
            .iter()
            .take(3)
            .any(|t| t.title.to_lowercase() == "deep end" && !t.artist.is_empty()));
        println!(
            "{:?}",
            hits.iter()
                .take(4)
                .map(|t| (&t.title, &t.artist, t.duration))
                .collect::<Vec<_>>()
        );
    }
    #[test]
    #[ignore = "Requires online metadata search"]
    fn second_query() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        assert!(!rt
            .block_on(catalog::search(&SearchService::new(), "bird sounds", 3))
            .is_empty());
    }
}
