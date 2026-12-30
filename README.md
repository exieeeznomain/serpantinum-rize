![RIZE popup showing Starboy by The Weeknd featuring Daft Punk](preview.png)

# RIZE for Serpantinum

Find a song, open a playlist or control playback without leaving your desktop. RIZE runs as a compact 384 × 384 Wayland popup anchored to your bar or dock. Closing the popup leaves your music playing.

## Requirements

Tested on Linux with Niri, Serpantinum 2.8.3, PipeWire and WirePlumber. Use a recent stable Rust toolchain, a C compiler, pkg-config and the Wayland and xkbcommon development libraries.

Install the runtime tools first. On Arch Linux, for example, run

```sh
sudo pacman -S --needed base-devel git rust wayland libxkbcommon ffmpeg wireplumber wl-clipboard python yt-dlp
```

If you use rustup, keep your existing Rust toolchain. Firefox is optional for large Apple Music imports.

## Marketplace installation

After installing RIZE from the marketplace, build the companion once and repeat this step after updates. The shell already manages the plugin directory.

```sh
cd "${XDG_DATA_HOME:-$HOME/.local/share}/serpantinum/plugins/exieeez.rize"
sh build-player.sh
```

## Manual installation

```sh
git clone https://github.com/exieeeznomain/serpantinum-rize.git
cd serpantinum-rize
./build-player.sh
serpantinum plugin validate .
serpantinum plugin link .
```

Keep the checkout in place. Serpantinum links it directly. The build installs the Rust companion under `$XDG_DATA_HOME/votify-dock` (normally `~/.local/share/votify-dock`). The shell plugin needs this companion.

## Set up the widget

Open **Settings → Bar → General** and drag **RIZE · Player** into a section. The dock button appears automatically when the dock is enabled. For background blur in Niri, include the rules from [player/niri.kdl](player/niri.kdl) in your compositor configuration.

## Controls

| Action | Result |
| --- | --- |
| Click the RIZE icon | Open or dismiss search |
| Right-click | Open the library |
| Middle-click | Open the current track |
| Click the cover | Expand the player and seek |
| Hover over the speaker | Adjust volume with the slider or wheel |
| Click the speaker | Mute or restore volume |
| Click shuffle in a playlist | Play a shuffled copy of the queue |
| Click outside | Close the popup |

The interface follows Serpantinum's language. English and Russian are included. Set `RIZE_LANG=en` or `RIZE_LANG=ru` before launching to override it.

## Playlists and playback

Open **Library → Import**, paste a public playlist link, check the track count and save. The importer supports Apple Music, Spotify, Deezer, YouTube Music, SoundCloud and Yandex Music. For Apple Music lists reaching the 300-track preview limit, RIZE temporarily opens headless Firefox with a disposable profile to request the remaining metadata through MusicKit.

Playlist order and duplicates are preserved for complete Apple Music imports. Imported tracks are catalog entries. Playback depends on finding a matching available recording. Region restrictions, private playlists and service changes can limit results. Only use content you have permission to play.

## Runtime and permissions

- **exec** launches the local companion via sh. When exec is granted, unloading the plugin starts a short-lived Python helper to stop playback over a local socket. The companion uses ffplay for playback, wpctl for per-player volume, yt-dlp for some metadata and stream lookups, and Python 3 with Firefox for long Apple Music imports.
- **network** allows track searches, artwork requests, playlist imports and streaming. The plugin checks this permission before starting the companion. Revoking it closes the popup and sends a local stop command to the playback service.
- **clipboard** enables copy and paste shortcuts via wl-copy and wl-paste in the popup. Revoking clipboard access closes the current popup.
- Search and import send requests to the relevant online services. The local library is stored in `playlists.json` beside the installed companion. MPRIS exposes playback controls and track metadata on the session bus.

## Memory

One paused session on Niri measured **68.7 MiB total PSS** across the open search popup (14.0 MiB), playback service (15.6 MiB) and ffplay (39.1 MiB). The separate Serpantinum shell and temporary import tools are excluded. Usage varies by device, playback state and library size.

## Updates and removal

Run `git pull --ff-only` and `./build-player.sh` to update a local checkout. Close the popup and stop playback before restarting RIZE to load the new service. Run `serpantinum plugin unlink exieeez.rize` to remove the local link. This keeps your playlists.

## License

The preview shows the current RIZE popup with sample playback data. The [Starboy album artwork](https://music.apple.com/us/song/1440870375) belongs to its respective rights holders and is excluded from the plugin license.

[GNU GPL v3](LICENSE). Inter is distributed under the [SIL Open Font License](player/assets/INTER_LICENSE.txt). The Wayland integration includes code adapted from [Smithay Client Toolkit](player/SCTK-LICENSE.txt).
