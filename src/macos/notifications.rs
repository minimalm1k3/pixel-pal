use serde::Serialize;
#[derive(Debug, Clone, Serialize)]
pub struct WinNotification {
    pub id: i64,
    pub app_name: String,
    pub primary_id: String,
    pub title: String,
    pub body: String,
}
