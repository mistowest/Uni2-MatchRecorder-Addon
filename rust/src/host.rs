//! JSON response model consumed by addon/main.lua (IPC protocol v1).
//!
//! Field shapes mirror EntryToJson/BuildHostJson in native/src/controller.cpp:
//! jobs use empty strings (not null) for absent paths and keep `chara_name`
//! as the original JSON array.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostState {
    pub proto: u32,
    pub host_pid: u32,
    pub host_version: String,
    pub updated_epoch: f64,
    pub updated_mono: f64,
    pub lua_session: String,
    pub ack_event: i64,
    pub cmd_seq: i64,
    pub cmd_result: Option<CommandResult>,
    pub state: String,
    pub status_text: String,
    pub detail: String,
    pub active_job: Option<String>,
    pub capture_elapsed: f64,
    pub active_matches: i32,
    pub active_reps: i32,
    pub active_offline: bool,
    pub output_dir: String,
    pub jobs: Vec<JobSummary>,
    pub last_error: String,
    pub host_config: HostConfig,
}

impl Default for HostState {
    fn default() -> Self {
        Self {
            proto: 1,
            host_pid: 0,
            host_version: String::new(),
            updated_epoch: 0.0,
            updated_mono: 0.0,
            lua_session: String::new(),
            ack_event: 0,
            cmd_seq: 0,
            cmd_result: None,
            state: "idle".into(),
            status_text: String::new(),
            detail: String::new(),
            active_job: None,
            capture_elapsed: 0.0,
            active_matches: 0,
            active_reps: 0,
            active_offline: false,
            output_dir: String::new(),
            jobs: Vec::new(),
            last_error: String::new(),
            host_config: HostConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommandResult {
    pub seq: i64,
    pub ok: bool,
    pub message: String,
    pub at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostConfig {
    pub geometry: String,
    pub offset: String,
    pub audio: String,
    pub audio_only_game: bool,
    pub audio_fallback: String,
    pub encoder: String,
}

/// Job row as emitted by EntryToJson (legacy history entry shape plus UID-less
/// fields visible to Lua).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JobSummary {
    pub job: String,
    pub kind: String,
    pub status: String,
    pub title: String,
    pub video: String,
    pub rep: String,
    pub duration: f64,
    pub size: i64,
    pub format: String,
    pub encode: String,
    pub crf: i32,
    pub created_epoch: f64,
    pub finished_epoch: f64,
    pub ending: String,
    pub winner: i32,
    pub chara_name: Vec<Value>,
    pub error: String,
    pub note: String,
    pub rep_name: String,
    pub rep_bytes: i64,
    pub offline: bool,
    pub matches: i32,
    pub rep_count: i32,
    pub reps: Vec<Value>,
    pub folder: String,
    pub profile: String,
    pub out_width: i32,
    pub out_height: i32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_payload_round_trips_with_lua_visible_fields() {
        let json = r#"{
            "proto":1,
            "host_pid":1234,
            "host_version":"1.3.0",
            "updated_epoch":1700000000.5,
            "lua_session":"123-abc",
            "ack_event":8,
            "cmd_seq":2,
            "cmd_result":{"seq":2,"ok":true,"message":"Folder opened","at":1700000000.5},
            "state":"capturing",
            "status_text":"Recording online series",
            "detail":"Match 2 - 1 replay(s)",
            "active_job":"series-a",
            "capture_elapsed":15.5,
            "active_matches":2,
            "active_reps":1,
            "active_offline":false,
            "output_dir":"/home/user/Videos/UNI2-Recordings",
            "jobs":[{
                "job":"series-a",
                "kind":"match",
                "status":"recording",
                "folder":"/tmp/series-a",
                "title":"series-a",
                "video":"",
                "rep":"",
                "chara_name":["Enkidu","Wagner"],
                "matches":2,
                "rep_count":1,
                "reps":[{"name":"match.rep","path":"/tmp/series-a/match.rep","rep_name":"match.rep","match_index":1,"chara_name":["Enkidu","Wagner"]}]
            }],
            "last_error":"",
            "host_config":{
                "geometry":"backbuffer",
                "offset":"0,0",
                "audio":"WASAPI process loopback (game only)",
                "audio_only_game":true,
                "audio_fallback":"default device loopback",
                "encoder":"internal libx264"
            }
        }"#;

        let host: HostState = serde_json::from_str(json).expect("valid host IPC payload");
        assert_eq!(host.ack_event, 8);
        assert_eq!(host.cmd_result.as_ref().unwrap().seq, 2);
        assert_eq!(host.jobs[0].reps[0]["match_index"], 1);
        assert_eq!(host.jobs[0].chara_name[0], "Enkidu");
        assert_eq!(host.jobs[0].video, "");
        assert!(host.host_config.audio_only_game);

        let encoded = serde_json::to_string(&host).expect("host payload serializes");
        let value: Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(value["cmd_result"]["at"], 1700000000.5);
        assert!(value["jobs"][0]["chara_name"].is_array());
        let decoded: HostState = serde_json::from_str(&encoded).expect("host payload round trips");
        assert_eq!(decoded, host);
    }
}
