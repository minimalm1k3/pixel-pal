use serde::Serialize;
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioBeatPayload {
    pub level: f32,
    pub bass: f32,
    pub beat: bool,
    pub spike: bool,
    pub bands: [f32; 5],
}
