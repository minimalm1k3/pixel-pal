fn get_foreground_app() -> (String, String) {
    let app = crate::macos::string(0).to_lowercase();
    let normalized = match app.as_str() {
        "music" | "музыка" => "applemusic",
        "visual studio code" => "code",
        "safari" => "safari",
        "xcode" => "xcode",
        _ => &app,
    };
    (
        normalized.to_string(),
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
fn media_script(player: &str, command: &str) -> Option<String> {
    let script = format!(
        "tell application \"{player}\"\nif not running then return \"\"\n{command}\nend tell"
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
fn media_players() -> Vec<&'static str> {
    let apps = crate::macos::string(3);
    ["Spotify", "Music"]
        .into_iter()
        .filter(|name| {
            apps.lines()
                .any(|a| a == *name || (*name == "Music" && a == "Музыка"))
        })
        .collect()
}
fn query_playing_media() -> MediaInfo {
    let mut result = MediaInfo::default();
    for player in media_players() {
        if let Some(data)=media_script(player,"return (player state as text) & linefeed & (player position as integer) & linefeed & (name of current track) & linefeed & (artist of current track)"){
 let mut parts=data.lines();
 let Some(state)=parts.next() else{continue};
 result=MediaInfo{position:parts.next().unwrap_or_default().parse().unwrap_or(0),has_session:true,playing:state=="playing",source_app:player.to_lowercase(),title:parts.next().unwrap_or_default().into(),artist:parts.next().unwrap_or_default().into()};
 if result.playing{break}
 }
    }
    result
}
pub fn control_media(action: &str) -> Result<(), String> {
    let command = match parse_media_action(action).ok_or("Unknown media action")? {
        MediaAction::Next => "next track",
        MediaAction::Prev => "previous track",
        MediaAction::Play => "play",
        MediaAction::Pause => "pause",
        MediaAction::TogglePlayPause => "playpause",
    };
    std::thread::spawn(move || {
        let current = query_playing_media();
        for player in media_players() {
            if current.source_app.is_empty() || player.eq_ignore_ascii_case(&current.source_app) {
                if media_script(player, command).is_some() {
                    request_media_refresh();
                    break;
                }
            }
        }
    });
    Ok(())
}
