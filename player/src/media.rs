use crate::{stream::StreamService, Track};
use mpris_server::{Metadata, PlaybackStatus, Player, Time, TrackId};
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::PathBuf,
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    process::{Child, Command},
    sync::{mpsc, watch},
};

#[derive(Serialize, Deserialize, Debug)]
pub enum Action {
    Queue(Vec<Track>, usize),
    Next,
    Previous,
    Toggle,
    Play,
    Pause,
    Stop,
    Seek(i64),
    Position(i64),
    Volume(u8),
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct State {
    pub track: Option<Track>,
    pub paused: bool,
    pub loading: bool,
    pub error: String,
    pub previous: bool,
    pub next: bool,
    #[serde(default)]
    pub position_us: i64,
    #[serde(default)]
    pub volume: Option<u8>,
}
type Sender = mpsc::UnboundedSender<Action>;

fn socket() -> PathBuf {
    PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").expect("Wayland runtime"))
        .join("votify-dock.sock")
}

async fn send_json(
    writer: &mut (impl AsyncWriteExt + Unpin),
    value: &impl Serialize,
) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(value)?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await
}

// Keep playback alive independently of the egui window. Only start the service
// on the first queue request. Reopening the window attaches to the same queue.
pub fn client(
    rt: &tokio::runtime::Runtime,
    ctx: eframe::egui::Context,
    tx: std::sync::mpsc::Sender<State>,
) -> Sender {
    let (out, mut commands) = mpsc::unbounded_channel();
    rt.spawn(async move {
        let notify = |state| {
            let _ = tx.send(state);
            ctx.request_repaint();
        };
        let mut pending=None;
        loop {
            let mut conn = UnixStream::connect(socket()).await;
            if conn.is_err() {
                let Some(action) = (if pending.is_some(){pending.take()}else{commands.recv().await}) else {
                    return;
                };
                if !matches!(action, Action::Queue(..)) {
                    continue;
                }
                let Ok(exe) = std::env::current_exe() else {
                    return;
                };
                if let Ok(mut proc) = Command::new(exe)
                    .arg("--player")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    tokio::spawn(async move {
                        let _ = proc.wait().await;
                    });
                    for _ in 0..60 {
                        tokio::time::sleep(Duration::from_millis(25)).await;
                        conn = UnixStream::connect(socket()).await;
                        if conn.is_ok() {
                            break;
                        }
                    }
                }
                if let Ok(s) = &mut conn {
                    if send_json(s, &action).await.is_err() {
                        continue;
                    }
                }
            }
            let Ok(stream) = conn else {
                notify(State {
                    error: "Не удалось открыть плеер".into(),
                    ..Default::default()
                });
                continue;
            };
            let peer=stream.peer_cred().ok().and_then(|p|p.pid());
            let (r, mut w) = stream.into_split();
            let mut lines = BufReader::new(r).lines();
            // An older player can finish its queue across a UI upgrade. It
            // reports transport changes but has no position or volume fields.
            let mut legacy:Option<State>=None;

            loop {
                tokio::select! {
                    line=lines.next_line()=> match line {
                        Ok(Some(line))=>if let Ok(mut state)=serde_json::from_str::<State>(&line){
                            if !line.contains("\"position_us\":"){

                                state.volume=legacy.as_ref().and_then(|s|s.volume);
                                legacy=Some(state.clone());
                            }
                            notify(state)
                        },
                        _=>break
                    },
                    cmd=commands.recv()=> match cmd{
                        Some(Action::Volume(v)) if legacy.is_some()=>{
                            if let (Some(pid),Some(state))=(peer,&mut legacy){
                                if legacy_volume(pid,v).await{state.volume=Some(v);notify(state.clone())}
                            }
                        }
                        Some(cmd @ Action::Queue(..)) if legacy.is_some()=>{
                            pending=Some(cmd);
                            let _=send_json(&mut w,&Action::Stop).await;
                            break
                        }
                        Some(cmd)=>if send_json(&mut w,&cmd).await.is_err(){break},
                        None=>return,
                    }
                }
            }
            drop(lines);
            drop(w);
            notify(State::default());
            if let Some(Action::Queue(rows,i))=&pending{
                notify(State{track:rows.get(*i).cloned(),loading:true,..Default::default()});
                for _ in 0..45{
                    if UnixStream::connect(socket()).await.is_err(){break}
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                if UnixStream::connect(socket()).await.is_ok(){
                    pending=None;
                    notify(State{error:"Не удалось обновить плеер".into(),..Default::default()});
                }
            }
        }
    });
    out
}

async fn legacy_volume(parent: i32, v: u8) -> bool {
    let Ok(children) =
        tokio::fs::read_to_string(format!("/proc/{parent}/task/{parent}/children")).await
    else {
        return false;
    };
    for pid in children.split_whitespace() {
        if tokio::fs::read_to_string(format!("/proc/{pid}/comm"))
            .await
            .is_ok_and(|cmd| cmd.trim() == "ffplay")
        {
            return Command::new("wpctl")
                .args(["set-volume", "--pid", pid, &format!("{v}%")])
                .status()
                .await
                .is_ok_and(|s| s.success());
        }
    }
    false
}

async fn serve(
    stream: UnixStream,
    mut states: watch::Receiver<State>,
    tx: Sender,
) -> io::Result<()> {
    let (r, mut w) = stream.into_split();
    let mut lines = BufReader::new(r).lines();
    states.mark_changed();
    loop {
        tokio::select! {
            line=lines.next_line()=>match line?{
                Some(line)=>if tx.send(serde_json::from_str(&line)?).is_err(){return Ok(())},
                None=>return Ok(()),
            },
            changed=states.changed()=>{
                if changed.is_err(){return Ok(())}
                let snapshot=states.borrow_and_update().clone();
                send_json(&mut w,&snapshot).await?;
            }
        }
    }
}
async fn register(tx: Sender) -> mpris_server::zbus::Result<Player> {
    let p = Player::builder("votify")
        .identity("RIZE")
        .desktop_entry("votify-dock")
        .can_play(true)
        .can_pause(true)
        .can_control(true)
        .build()
        .await?;
    let send = move |a| {
        let _ = tx.send(a);
    };
    macro_rules! bind {
        ($method:ident,$action:ident) => {{
            let send = send.clone();
            p.$method(move |_| send(Action::$action));
        }};
    }
    bind!(connect_play_pause, Toggle);
    bind!(connect_pause, Pause);
    bind!(connect_play, Play);
    bind!(connect_next, Next);
    bind!(connect_previous, Previous);
    bind!(connect_stop, Stop);
    let volume = send.clone();
    p.connect_set_volume(move |_, v| {
        volume(Action::Volume((v.clamp(0., 1.) * 100.).round() as u8))
    });
    let seek = send.clone();
    p.connect_seek(move |_, delta| seek(Action::Seek(delta.as_micros())));
    p.connect_set_position(move |p, id, pos| {
        if p.metadata().trackid().as_ref() == Some(id) {
            send(Action::Position(pos.as_micros()))
        }
    });
    tokio::task::spawn_local(p.run());
    Ok(p)
}

struct Audio {
    child: Child,
    url: String,
    start: Instant,
    offset: i64,
    paused: bool,
}
impl Audio {
    fn start(url: String, offset: i64) -> io::Result<Self> {
        if !url.starts_with("https://") {
            return Err(io::Error::other("Требуется HTTPS"));
        }
        let mut cmd = Command::new("ffplay");
        cmd.args([
            "-nodisp",
            "-autoexit",
            "-vn",
            "-loglevel",
            "error",
            "-rw_timeout",
            "12000000",
            "-reconnect", "1",
            "-reconnect_on_network_error", "1",
            "-reconnect_on_http_error", "5xx",
            "-reconnect_max_retries", "2",
            "-reconnect_delay_max", "3",
        ]);
        if offset > 0 {
            cmd.arg("-ss").arg(format!("{:.3}", offset as f64 / 1e6));
        }
        cmd.arg("-i")
            .arg(&url)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        let child = cmd.spawn()?;
        Ok(Self {
            child,
            url,
            start: Instant::now(),
            offset,
            paused: false,
        })
    }
    fn position(&self) -> i64 {
        self.offset
            + if self.paused {
                0
            } else {
                self.start.elapsed().as_micros() as i64
            }
    }
    fn pause(&mut self, paused: bool) {
        if self.paused == paused {
            return;
        }
        if let Some(pid) = self.child.id() {
            // Only signal this service's own unreaped child.
            if unsafe {
                libc::kill(
                    pid as i32,
                    if paused { libc::SIGSTOP } else { libc::SIGCONT },
                )
            } == 0
            {
                self.offset = self.position();
                self.start = Instant::now();
                self.paused = paused;
            }
        }
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = tokio::task::LocalSet::new().block_on(&rt, service());
    rt.shutdown_background();
    result
}

async fn service() -> Result<(), Box<dyn std::error::Error>> {
    let lock = std::fs::File::create(socket().with_extension("lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock)?;
    let _ = std::fs::remove_file(socket());
    let listener = UnixListener::bind(socket())?;
    let (tx, mut commands) = mpsc::unbounded_channel();
    let (states, _) = watch::channel(State::default());
    let mut streams = StreamService::new();
    let mut queue = Vec::new();
    let mut index = 0;
    let mut state = State::default();
    let mut audio: Option<Audio> = None;
    let mut player: Option<Player> = None;
    let mut resolve: Option<tokio::task::JoinHandle<Result<(Track, String), &'static str>>> = None;
    let mut volume = None;
    let mut pending_volume = false;
    let mut retry_offset = None;
    // Hold a resolved stream without starting ffplay when paused during lookup.
    let mut ready_url = None;
    let mut generation = 0u64;
    let mut idle = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    loop {
        let mut retry = false;
        let mut load = false;
        let mut resolved_metadata = false;
        tokio::select! {
            conn=listener.accept()=>{
                tokio::spawn(serve(conn?.0,states.subscribe(),tx.clone()));
                continue
            }
            Some(action)=commands.recv()=>match action{
                Action::Queue(rows,i) if i<rows.len()=>{queue=rows;index=i;load=true}
                Action::Next if index+1<queue.len()=>{index+=1;load=true}
                Action::Previous if index>0=>{index-=1;load=true}
                Action::Volume(value)=>{
                    volume=Some(value.min(100));
                    pending_volume=true;
                }
                Action::Stop=>{
                    state=State::default();
                    queue=Vec::new();
                    index=0;
                    audio=None;
                    ready_url=None;
                    if let Some(job)=resolve.take(){job.abort()}
                }
                Action::Pause|Action::Play|Action::Toggle=>{
                    if let Some(a)=&mut audio{
                        a.pause(match action{Action::Toggle=>!a.paused,Action::Pause=>true,_=>false});
                        state.paused=a.paused;
                    } else if resolve.is_some() || ready_url.is_some() {
                        state.paused=match action {
                            Action::Toggle=>!state.paused,
                            Action::Pause=>true,
                            _=>false,
                        };
                    } else if state.track.is_some() && !matches!(action,Action::Pause) {
                        load=true;
                    }
                }
                Action::Seek(_) | Action::Position(_)=>{
                    if let (Some(a),Some(t))=(&mut audio,&state.track){
                        let pos=match action{Action::Seek(d)=>a.position().saturating_add(d),Action::Position(v)=>v,_=>0};
                        let pos=pos.clamp(0,(t.duration as i64).saturating_mul(1_000_000).max(0));
                        let mut replacement=Audio::start(a.url.clone(),pos)?;
                        replacement.pause(a.paused);
                        *a=replacement;pending_volume=volume.is_some();
                        if let Some(p)=&player{
                            p.set_position(Time::from_micros(pos));
                            p.seeked(p.position()).await?;
                        }
                    }
                }
                _=>continue
            },
            resolved=async{resolve.as_mut().unwrap().await},if resolve.is_some()=>{
                resolve=None;
                state.loading=false;
                match resolved {
                    Ok(Ok((resolved_track,url)))=>{
                        resolved_metadata=resolved_track.platform=="lookup";
                        state.track=Some(resolved_track);
                        ready_url=Some(url);
                    }
                    Ok(Err(message))=>state.error=message.into(),
                    Err(_)=>state.error="Сбой загрузки трека".into(),
                }
                if ready_url.is_none(){state.paused=true;}
            }
            _=tick.tick()=>{
                if let Some(a)=&mut audio{
                    if let Some(code)=a.child.try_wait()?{
                        // ffplay can exit successfully even when opening the input failed.
                        let expected=state.track.as_ref().map_or(0,|t|t.duration.saturating_mul(1_000_000));
                        let elapsed=a.position().max(0) as u64;
                        let failed=!code.success() || elapsed<1_000_000 || elapsed.saturating_add(5_000_000)<expected;
                        audio=None;
                        if failed{
                            streams=StreamService::new();
                            if retry_offset.is_none() {
                                retry_offset=Some((elapsed as i64 - 2_000_000).max(0));
                                retry=true;
                                load=true;
                            } else {
                                state.paused=true;
                                state.error="Поток прервался. Нажми ▶ для повтора".into();
                            }
                        }else{
                            state=State::default();
                            if index+1<queue.len(){index+=1;load=true}
                        }
                    }else{
                        state.position_us=a.position();
                        if let Some(p)=&player{p.set_position(Time::from_micros(state.position_us));}
                        if !pending_volume{

                            continue
                        }
                    }
                }else{
                    if ready_url.is_none() && resolve.is_none() && states.receiver_count()==0 && idle.elapsed()>Duration::from_secs(3){break}
                    continue
                }
            }
        }
        if load {
            ready_url = None;
            audio = None;
            generation += 1;
            if let Some(job) = resolve.take() {
                job.abort()
            }
            let track = if retry {
                state.track.clone().unwrap_or_else(|| queue[index].clone())
            } else {
                retry_offset = None;
                queue[index].clone()
            };
            state = State {
                track: Some(track.clone()),
                loading: true,
                previous: index > 0,
                next: index + 1 < queue.len(),
                ..Default::default()
            };
            let service = streams.clone();
            resolve = Some(tokio::spawn(async move {
                let mut track = track;
                if track.platform == "lookup" && !retry {
                    let hits=crate::catalog::recordings(&track).await;
                    if hits.is_empty(){return Err("Не найдена точная версия трека");}
                    for hit in hits.into_iter().take(3) {
                        if let Some(url)=service.resolve_youtube_stream_url(&hit.id).await {
                            track.url=hit.id;
                            if track.cover.is_empty(){track.cover=hit.cover;}
                            track.duration=hit.duration;
                            return Ok((track,url));
                        }
                    }
                    return Err("Не удалось получить аудиопоток");
                }
                let id = if track.platform == "lookup" {
                    &track.url
                } else {
                    &track.id
                };
                service
                    .resolve_youtube_stream_url(id)
                    .await
                    .map(|url| (track, url))
                    .ok_or("Не удалось получить аудиопоток")
            }));
        }
        if !state.paused {
            if let Some(url) = ready_url.take() {
                match Audio::start(url, retry_offset.unwrap_or(0)) {
                    Ok(a) => {
                        audio = Some(a);
                        pending_volume = volume.is_some();
                    }
                    Err(e) => {
                        state.error = format!("ffplay: {e}");
                        state.paused = true;
                    }
                }
            }
        }
        if let Some(a) = &audio {
            state.position_us = a.position();
            if pending_volume {
                if let (Some(pid), Some(level)) = (a.child.id(), volume) {
                    // Limit volume changes to this player's PipeWire stream.
                    let result = Command::new("wpctl")
                        .args([
                            "set-volume",
                            "--pid",
                            &pid.to_string(),
                            &format!("{level}%"),
                        ])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .await;
                    pending_volume = !matches!(result,Ok(status) if status.success());
                    if pending_volume && a.start.elapsed() > Duration::from_secs(5) {
                        state.error = "Не удалось изменить громкость".into();
                        pending_volume = false;
                    }
                }
            }
        }
        state.volume = volume;
        if let Some(t) = &state.track {
            if player.is_none() {
                match register(tx.clone()).await {
                    Ok(p) => player = Some(p),
                    Err(e) => {
                        eprintln!("MPRIS: {e}");
                        state.error = "MPRIS недоступен".into()
                    }
                }
            }
            if let Some(p) = &player {
                if load || p.metadata().trackid().is_none() || resolved_metadata {
                    let id = TrackId::try_from(format!("/votify/track/{generation}"))?;
                    p.set_position(Time::ZERO);
                    p.set_metadata(
                        Metadata::builder()
                            .trackid(id)
                            .title(t.title.clone())
                            .artist([t.artist.clone()])
                            .art_url(t.cover.clone())
                            .url(format!(
                                "https://www.youtube.com/watch?v={}",
                                if t.platform == "lookup" {
                                    &t.url
                                } else {
                                    &t.id
                                }
                            ))
                            .length(Time::from_secs(t.duration as i64))
                            .build(),
                    )
                    .await?;
                    p.set_can_go_next(state.next).await?;
                    p.set_can_go_previous(state.previous).await?;
                }
                if let Some(level) = volume {
                    p.set_volume(f64::from(level) / 100.).await?;
                }
                p.set_can_seek(audio.is_some() && t.duration > 0).await?;
                p.set_playback_status(if ready_url.is_some() || (state.loading && state.paused) {
                    PlaybackStatus::Paused
                } else if audio.is_none() {
                    PlaybackStatus::Stopped
                } else if state.paused {
                    PlaybackStatus::Paused
                } else {
                    PlaybackStatus::Playing
                })
                .await?;
            }
        } else {
            idle = Instant::now();
            player = None;
        }
        states.send_replace(state.clone());
    }
    let _ = std::fs::remove_file(socket());
    Ok(())
}
