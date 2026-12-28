//! Versioned JSON types shared with addon/main.lua (IPC protocol v1).

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

pub const IPC_PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IpcState {
    pub proto: u32,
    pub session: String,
    pub seq: u64,
    pub rev: u64,
    pub time_ms: u64,
    pub clock: f64,
    pub epoch: u64,
    pub scene: i32,
    pub scene_frames: u32,
    pub in_match: bool,
    pub online: bool,
    pub spectating: bool,
    pub training: bool,
    pub phase: String,
    pub job: String,
    pub active: ActiveSession,
    pub events: BTreeMap<String, IpcEvent>,
    pub cmd: IpcCommand,
    pub settings: RecorderSettings,
}

impl Default for IpcState {
    fn default() -> Self {
        Self {
            proto: IPC_PROTOCOL_VERSION,
            session: String::new(),
            seq: 0,
            rev: 0,
            time_ms: 0,
            clock: 0.0,
            epoch: 0,
            scene: 0,
            scene_frames: 0,
            in_match: false,
            online: false,
            spectating: false,
            training: false,
            phase: "idle".into(),
            job: String::new(),
            active: ActiveSession::default(),
            events: BTreeMap::new(),
            cmd: IpcCommand::default(),
            settings: RecorderSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActiveSession {
    pub job: String,
    pub phase: String,
    pub offline: bool,
    pub match_index: u32,
    pub match_active: bool,
    pub started_clock: f64,
    pub ended_clock: f64,
    pub rep_name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IpcCommand {
    pub seq: u64,
    pub name: String,
    pub arg: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecorderSettings {
    pub enabled: bool,
    pub format: String,
    pub encode: String,
    pub crf: u8,
    pub tail_sec: u8,
    pub output_dir: String,
    pub hud: bool,
    pub quality: String,
    pub fps: u8,
    pub language: String,
}

impl Default for RecorderSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            format: "mp4".into(),
            encode: "copy".into(),
            crf: 20,
            tail_sec: 0,
            output_dir: String::new(),
            hud: true,
            quality: "leve".into(),
            fps: 60,
            language: "en".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IpcEvent {
    pub id: u64,
    #[serde(rename = "type")]
    pub kind: IpcEventKind,
    #[serde(default)]
    pub job: String,
    #[serde(default)]
    pub clock: f64,
    #[serde(default)]
    pub time: u64,
    #[serde(default)]
    pub payload: EventPayload,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IpcEventKind {
    Prepare,
    Started,
    Ended,
    Finish,
    Abort,
    Shutdown,
    Unknown,
}

impl<'de> Deserialize<'de> for IpcEventKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "prepare" => Self::Prepare,
            "started" => Self::Started,
            "ended" => Self::Ended,
            "finish" => Self::Finish,
            "abort" => Self::Abort,
            "shutdown" => Self::Shutdown,
            _ => Self::Unknown,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EventPayload {
    pub offline: bool,
    pub local_side: Option<i32>,
    pub match_index: Option<u32>,
    pub start_clock: Option<f64>,
    pub fallback: bool,
    pub ending: Option<String>,
    pub winner: Option<i32>,
    pub chara: Option<Vec<i32>>,
    pub chara_name: Option<Vec<String>>,
    pub steam_id: Option<Vec<String>>,
    pub rep_name: Option<String>,
    pub rep_bytes: Option<u64>,
    pub save_error: Option<String>,
    pub no_capture: bool,
    pub reason: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_lua_state_and_event_map() {
        let json = r#"{
            "proto":1,
            "session":"123-abc",
            "seq":9,
            "rev":4,
            "epoch":1700000000,
            "phase":"recording",
            "job":"20261228-120000",
            "active":{
                "job":"20261228-120000",
                "phase":"recording",
                "offline":true,
                "match_index":2,
                "match_active":true,
                "started_clock":12.5,
                "ended_clock":0,
                "rep_name":""
            },
            "events":{"7":{
                "id":7,
                "type":"ended",
                "job":"20261228-120000",
                "time":1700000000,
                "payload":{
                    "offline":false,
                    "match_index":2,
                    "chara":[3,8],
                    "chara_name":["Enkidu","Wagner"],
                    "steam_id":["111","222"],
                    "rep_name":"match.rep"
                }
            }},
            "cmd":{},
            "settings":{"enabled":true,"format":"mkv","fps":30}
        }"#;

        let state: IpcState = serde_json::from_str(json).expect("valid IPC v1 state");
        assert_eq!(state.proto, IPC_PROTOCOL_VERSION);
        assert_eq!(state.active.match_index, 2);
        assert_eq!(state.events["7"].kind, IpcEventKind::Ended);
        assert_eq!(state.events["7"].payload.match_index, Some(2));
        assert_eq!(state.events["7"].payload.chara.as_ref().unwrap(), &[3, 8]);
        assert_eq!(
            state.events["7"].payload.rep_name.as_deref(),
            Some("match.rep")
        );
        assert_eq!(state.settings.format, "mkv");
        assert_eq!(state.settings.fps, 30);
    }

    #[test]
    fn unknown_event_types_fall_back_without_rejecting_the_ipc_state() {
        let event: IpcEvent = serde_json::from_str(
            r#"{"id":1,"type":"future_event","job":"job-a","payload":{"offline":false,"future":true},"future_field":42}"#,
        )
        .expect("unknown event types and fields are ignored");
        assert_eq!(event.kind, IpcEventKind::Unknown);
    }
}
