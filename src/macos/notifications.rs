use serde::Serialize;
#[derive(Debug, Clone, Serialize)]
pub struct WinNotification {
    pub id: i64,
    pub app_name: String,
    pub primary_id: String,
    pub title: String,
    pub body: String,
    pub launch_args: String,
    pub activation_type: String,
}

use crate::{
    events::{AppEvent, EventBus},
    storage::AppSettings,
};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn is_browser_app(app_name: &str) -> bool {
    let low = app_name.to_ascii_lowercase();
    [
        "chrome", "chromium", "safari", "edge", "firefox", "brave", "arc", "opera", "vivaldi",
        "yandex", "zen", "orion",
    ]
    .iter()
    .any(|b| low.contains(b))
}

fn looks_like_domain(s: &str) -> bool {
    let t = s.trim();
    if t.len() < 4 || t.len() > 120 || t.contains(char::is_whitespace) || !t.contains('.') {
        return false;
    }
    let host = t.split('/').next().unwrap_or(t);
    let host = host.split(':').next().unwrap_or(host);
    if host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    let Some((_, tld)) = host.rsplit_once('.') else {
        return false;
    };
    if tld.len() < 2 || tld.len() > 12 || !tld.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    if matches!(
        tld.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "mp4" | "mkv" | "mov" | "avi" | "mp3"
            | "wav" | "pdf" | "zip" | "rar" | "dmg" | "exe" | "txt" | "json" | "log" | "doc"
            | "docx" | "xls" | "xlsx" | "ppt" | "pptx"
    ) {
        return false;
    }
    host.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

fn extract_banner_url(app_name: &str, lines: &[String]) -> String {
    for line in lines {
        for tok in line.split_whitespace() {
            let t = tok.trim_matches(|c| matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | ',' | ';'));
            if t.starts_with("https://") || t.starts_with("http://") {
                return t.to_string();
            }
        }
    }
    if is_browser_app(app_name) {
        for line in lines {
            let trimmed = line.trim().trim_start_matches("from ").trim_start_matches("от ");
            if looks_like_domain(trimmed) {
                return format!("https://{trimmed}");
            }
        }
    }
    String::new()
}

pub fn spawn_notification_watcher(bus: EventBus, settings: Arc<Mutex<AppSettings>>) {
    std::thread::spawn(move || {
        let mut previous = HashSet::new();
        let mut sequence = 0;
        loop {
            std::thread::sleep(Duration::from_millis(700));
            let enabled = {
                let s = settings.lock().unwrap();
                s.notifications_enabled && !s.dnd
            };
            if !enabled {
                previous.clear();
                continue;
            }
            let raw = crate::macos::string(6);
            let Ok(rows) = serde_json::from_str::<Vec<Vec<String>>>(&raw) else {
                continue;
            };
            let current: HashSet<_> = rows.into_iter().filter(|row| row.len() >= 2).collect();
            for lines in current.difference(&previous) {
                sequence += 1;
                let launch_args = extract_banner_url(&lines[0], &lines[1..]);
                bus.send(AppEvent::WinNotification(WinNotification {
                    id: sequence,
                    app_name: lines[0].clone(),
                    primary_id: String::new(),
                    title: lines[1].clone(),
                    body: lines[2..].join("\n"),
                    launch_args,
                    activation_type: String::new(),
                }));
            }
            previous = current;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_url_or_domain_from_macos_browser_banner() {
        let lines = vec!["youtube.com".into(), "New video uploaded".into()];
        assert_eq!(extract_banner_url("Google Chrome", &lines), "https://youtube.com");

        let with_url = vec!["Check https://www.avito.ru/items/123".into()];
        assert_eq!(
            extract_banner_url("Google Chrome", &with_url),
            "https://www.avito.ru/items/123"
        );

        let file_msg = vec!["report.pdf".into(), "Downloaded".into()];
        assert_eq!(extract_banner_url("Google Chrome", &file_msg), "");
        assert_eq!(extract_banner_url("Telegram", &lines), "");
    }
}
