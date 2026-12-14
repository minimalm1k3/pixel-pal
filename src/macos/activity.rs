fn normalize_mac_app(localized: &str, bundle: &str) -> String {
    let app = localized.trim().to_lowercase();
    let id = bundle.trim().to_lowercase();
    let by_bundle = match id.as_str() {
        "com.apple.music" => Some("applemusic"),
        "com.apple.safari" => Some("safari"),
        "com.apple.dt.xcode" => Some("xcode"),
        "com.apple.terminal" => Some("terminal"),
        "com.googlecode.iterm2" => Some("iterm2"),
        "com.apple.mobilesms" => Some("messages"),
        "com.apple.facetime" => Some("facetime"),
        "com.apple.preview" => Some("preview"),
        "com.apple.ibooksx" => Some("books"),
        "com.apple.iwork.pages" => Some("pages"),
        "com.apple.iwork.numbers" => Some("numbers"),
        "com.apple.iwork.keynote" => Some("keynote"),
        "com.apple.notes" => Some("notes"),
        "com.apple.quicktimeplayerx" => Some("quicktime"),
        "com.apple.tv" => Some("movies"),
        "com.microsoft.vscode" | "com.microsoft.vscodeinsiders" => Some("code"),
        "com.microsoft.edgemac" => Some("msedge"),
        "com.microsoft.word" => Some("winword"),
        "com.microsoft.excel" => Some("excel"),
        "com.microsoft.powerpoint" => Some("powerpnt"),
        "com.brave.browser" => Some("brave"),
        "com.operasoftware.operagx" => Some("opera_gx"),
        "ru.yandex.desktop.yandexbrowser" => Some("browser"),
        "ru.yandex.desktop.music" => Some("yandexmusic"),
        "com.colliderli.iina" => Some("iina"),
        "dev.warp.warp-stable" => Some("warp"),
        "com.mitchellh.ghostty" => Some("ghostty"),
        "net.kovidgoyal.kitty" => Some("kitty"),
        "com.sublimetext.4" | "com.sublimetext.3" => Some("sublime_text"),
        "com.google.android.studio" => Some("android studio"),
        _ => None,
    };
    if let Some(name) = by_bundle {
        return name.to_string();
    }
    if id.starts_with("com.jetbrains.intellij") {
        return "idea64".into();
    }
    if id.starts_with("com.jetbrains.pycharm") {
        return "pycharm64".into();
    }
    if id.starts_with("com.jetbrains.webstorm") {
        return "webstorm64".into();
    }
    if id.starts_with("com.jetbrains.clion") {
        return "clion64".into();
    }
    if id.starts_with("com.jetbrains.goland") {
        return "goland64".into();
    }
    if id.starts_with("com.jetbrains.rustrover") {
        return "rustrover64".into();
    }
    if id.starts_with("com.jetbrains.datagrip") {
        return "datagrip64".into();
    }
    if id.starts_with("com.jetbrains.phpstorm") {
        return "phpstorm64".into();
    }
    if id.starts_with("com.jetbrains.rider") {
        return "rider".into();
    }
    let normalized = match app.as_str() {
        "music" | "музыка" => "applemusic",
        "яндекс музыка" | "yandex music" => "yandexmusic",
        "youtube music" => "youtube-music",
        "visual studio code" | "code - insiders" => "code",
        "microsoft edge" => "msedge",
        "brave browser" => "brave",
        "opera gx" => "opera_gx",
        "zen browser" => "zen",
        "yandex" | "яндекс" | "яндекс браузер" => "browser",
        "терминал" => "terminal",
        "iterm" | "iterm2" => "iterm2",
        "sublime text" => "sublime_text",
        "intellij idea" => "idea64",
        "pycharm" => "pycharm64",
        "webstorm" => "webstorm64",
        "clion" => "clion64",
        "goland" => "goland64",
        "rustrover" => "rustrover64",
        "datagrip" => "datagrip64",
        "phpstorm" => "phpstorm64",
        "microsoft word" => "winword",
        "microsoft powerpoint" => "powerpnt",
        "просмотр" => "preview",
        "книги" => "books",
        "заметки" => "notes",
        "сообщения" => "messages",
        "quicktime player" => "quicktime",
        "tv" => "movies",
        _ => &app,
    };
    normalized.to_string()
}

fn get_foreground_app() -> (String, String) {
    let app = crate::macos::string(0);
    let bundle = crate::macos::string(8);
    (
        normalize_mac_app(&app, &bundle),
        crate::macos::string(4).to_lowercase(),
    )
}
fn query_recycle_bin_count() -> Option<i64> {
    let home = std::env::var_os("HOME")?;
    Some(
        std::fs::read_dir(std::path::PathBuf::from(home).join(".Trash"))
            .ok()?
            .count() as i64,
    )
}
fn is_call_mic_active() -> bool {
    extern "C" {
        fn pal_mic() -> bool;
    }
    unsafe { pal_mic() }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Player {
    Music,
    Spotify,
    Vlc,
}

impl Player {
    fn bundle(self) -> &'static str {
        match self {
            Self::Music => "com.apple.Music",
            Self::Spotify => "com.spotify.client",
            Self::Vlc => "org.videolan.vlc",
        }
    }

    fn source(self) -> &'static str {
        match self {
            Self::Music => "applemusic",
            Self::Spotify => "spotify",
            Self::Vlc => "vlc",
        }
    }

    fn query(self) -> &'static str {
        match self {
            Self::Vlc => "return (playing as text) & linefeed & (current time as integer) & linefeed & (name of current item)",
            _ => "return ((player state is playing) as text) & linefeed & (player position as integer) & linefeed & (name of current track) & linefeed & (artist of current track)",
        }
    }

    fn command(self, action: MediaAction) -> &'static str {
        use MediaAction::*;
        match (self, action) {
            (Self::Vlc, Next) => "next",
            (Self::Vlc, Prev) => "previous",
            (Self::Vlc, Play) => "if not playing then play",
            (Self::Vlc, Pause) => "if playing then play",
            (Self::Vlc, TogglePlayPause) => "play",
            (_, Next) => "next track",
            (_, Prev) => "previous track",
            (_, Play) => "play",
            (_, Pause) => "pause",
            (_, TogglePlayPause) => "playpause",
        }
    }

    fn script(self, command: &str) -> Option<String> {
        // Only fixed bundle identifiers and commands, never track or client text.
        let script = format!(
            "with timeout of 2 seconds\ntell application id \"{}\"\nif not running then return \"\"\n{command}\nend tell\nend timeout",
            self.bundle()
        );
        let result = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .output()
            .ok()?;
        result
            .status
            .success()
            .then(|| String::from_utf8_lossy(&result.stdout).trim().to_owned())
    }

    fn parse(self, data: &str) -> Option<MediaInfo> {
        let mut lines = data.lines();
        let playing = lines.next()?.parse().ok()?;
        let position = lines.next()?.parse::<i64>().ok()?.max(0);
        let title = lines.next()?.trim();
        if title.is_empty() || title == "missing value" {
            return None;
        }
        Some(MediaInfo {
            has_session: true,
            playing,
            position,
            source_app: self.source().into(),
            title: title.into(),
            artist: lines.next().unwrap_or_default().into(),
        })
    }
}

enum MediaRequest {
    Poll,
    Control(MediaAction, String),
}
struct MediaWorker {
    requests: std::sync::mpsc::SyncSender<MediaRequest>,
    snapshot: std::sync::Arc<std::sync::Mutex<MediaInfo>>,
}
fn media_worker() -> &'static MediaWorker {
    static WORKER: std::sync::OnceLock<MediaWorker> = std::sync::OnceLock::new();
    WORKER.get_or_init(|| {
        let (requests, rx) = std::sync::mpsc::sync_channel(8);
        let snapshot = std::sync::Arc::new(std::sync::Mutex::new(MediaInfo::default()));
        let latest = snapshot.clone();
        std::thread::spawn(move || {
            let mut last = String::new();
            while let Ok(request) = rx.recv() {
                let bundles = crate::macos::string(7);
                let mut players = [Player::Spotify, Player::Music, Player::Vlc];
                players.sort_by_key(|p| p.source() != last);
                let running = |player: Player| {
                    bundles
                        .lines()
                        .any(|id| id.eq_ignore_ascii_case(player.bundle()))
                };
                if let MediaRequest::Control(action, source) = request {
                    // Don't redirect a delayed command to a different player.
                    if let Some(player) = players
                        .iter()
                        .find(|p| p.source() == source && running(**p))
                    {
                        player.script(player.command(action));
                    }
                }
                let mut selected = MediaInfo::default();
                for player in players.into_iter().filter(|p| running(*p)) {
                    if let Some(info) = player
                        .script(player.query())
                        .and_then(|data| player.parse(&data))
                    {
                        if info.playing || !selected.has_session {
                            selected = info;
                        }
                        if selected.playing {
                            break;
                        }
                    }
                }
                last = selected.source_app.clone();
                *latest.lock().unwrap() = selected;
            }
        });
        MediaWorker { requests, snapshot }
    })
}

// A permission dialog can block Apple Events. Keep typing cadence and focus sampling independent.
fn query_playing_media() -> MediaInfo {
    let worker = media_worker();
    let _ = worker.requests.try_send(MediaRequest::Poll);
    worker.snapshot.lock().unwrap().clone()
}
pub fn control_media(action: &str) -> Result<(), String> {
    let action = parse_media_action(action).ok_or("Unknown media action")?;
    let worker = media_worker();
    let source = worker.snapshot.lock().unwrap().source_app.clone();
    if source.is_empty() {
        return Err("No active media session".into());
    }
    worker
        .requests
        .try_send(MediaRequest::Control(action, source))
        .map_err(|_| "Media player busy")?;
    request_media_refresh();
    Ok(())
}

#[test]
fn mac_media_sessions() {
    let song = Player::Music.parse("true\n98\nТрек\nИсполнитель").unwrap();
    assert!(song.playing && is_music_app(&song.source_app));
    assert_eq!(song.position, 98);
    assert_eq!(song.artist, "Исполнитель");
    let video = Player::Vlc.parse("false\n1\nVideo.mp4").unwrap();
    assert!(!video.playing && is_video_app(&video.source_app));
    assert!(Player::Spotify.parse("").is_none());
    assert!(Player::Vlc.parse("false\n0\nmissing value").is_none());
    assert_eq!(
        Player::Vlc.command(MediaAction::Pause),
        "if playing then play"
    );
}

#[test]
fn mac_app_classification() {
    assert!(is_browser_app(&normalize_mac_app("Microsoft Edge", "com.microsoft.edgemac")));
    assert!(is_browser_app(&normalize_mac_app("Brave Browser", "")));
    assert!(is_browser_app(&normalize_mac_app("Яндекс", "ru.yandex.desktop.yandexbrowser")));
    assert!(is_coding_app(&normalize_mac_app("Терминал", "com.apple.Terminal")));
    assert!(is_coding_app(&normalize_mac_app("IntelliJ IDEA", "com.jetbrains.intellij")));
    assert!(is_coding_app(&normalize_mac_app("RustRover", "")));
    assert!(is_coding_app(&normalize_mac_app("Warp", "dev.warp.Warp-Stable")));
    assert!(is_reading_app(&normalize_mac_app("Просмотр", "com.apple.Preview"), "", false));
    assert!(is_reading_app(&normalize_mac_app("Microsoft Word", "com.microsoft.Word"), "", false));
    assert!(is_chat_app(&normalize_mac_app("Сообщения", "com.apple.MobileSMS")));
    assert!(is_music_app(&normalize_mac_app("Яндекс Музыка", "")));
    assert!(is_video_app(&normalize_mac_app("IINA", "com.colliderli.iina")));
}
