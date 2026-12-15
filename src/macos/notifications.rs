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
                bus.send(AppEvent::WinNotification(WinNotification {
                    id: sequence,
                    app_name: lines[0].clone(),
                    primary_id: String::new(),
                    title: lines[1].clone(),
                    body: lines[2..].join("\n"),
                    launch_args: String::new(),
                    activation_type: String::new(),
                }));
            }
            previous = current;
        }
    });
}
