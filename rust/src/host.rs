//! JSON response model consumed by addon/main.lua (IPC protocol v1).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HostState {
    pub proto: u32,
    pub host_pid: u32,
    pub host_version: String,
    pub updated_epoch: u64,
    pub updated_mono: f64,
    pub lua_session: String,
    pub ack_event: u64,
    pub cmd_seq: u64,
    pub cmd_result: Option<CommandResult>,
    pub state: String,
    pub status_text: String,
    pub detail: String,
    pub active_job: Option<String>,
    pub capture_elapsed: f64,
    pub active_matches: u32,
    pub active_reps: u32,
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
            updated_epoch: 0,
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
    pub seq: u64,
    pub ok: bool,
    pub message: String,
    pub at: u64,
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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct JobSummary {
    pub job: String,
    pub kind: String,
    pub status: String,
    pub title: String,
    pub video: Option<String>,
    pub rep: Option<String>,
    pub folder: String,
    pub duration: f64,
    pub size: u64,
    pub format: String,
    pub encode: String,
    pub crf: u8,
    pub created_epoch: u64,
    pub finished_epoch: u64,
    pub ending: String,
    pub winner: i32,
    pub chara_name: String,
    pub error: String,
    pub note: String,
    pub rep_name: String,
    pub rep_bytes: u64,
    pub offline: bool,
    pub matches: u32,
    pub rep_count: u32,
    pub reps: Vec<ReplaySummary>,
    pub profile: String,
    pub out_width: u32,
    pub out_height: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplaySummary {
    pub name: String,
    pub path: String,
    pub rep_name: String,
    pub match_index: u32,
    pub ending: String,
    pub winner: i32,
    pub chara_name: String,
    pub rep_bytes: u64,
    pub offline: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_payload_round_trips_with_lua_visible_fields() {
        let json = r#"{
            "proto":1,
            "host_pid":1234,
            "host_version":"0.1.0",
            "updated_epoch":1700000000,
            "lua_session":"123-abc",
            "ack_event":8,
            "cmd_seq":2,
            "cmd_result":{"seq":2,"ok":true,"message":"Folder opened","at":1700000000},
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
                "matches":2,
                "rep_count":1,
                "reps":[{"name":"match.rep","path":"/tmp/series-a/match.rep","match_index":1}]
            }],
            "last_error":"",
            "host_config":{
                "geometry":"backbuffer",
                "offset":"0,0",
                "audio":"WASAPI process loopback (game only)",
                "audio_only_game":true,
                "audio_fallback":"",
                "encoder":"internal"
            }
        }"#;

        let host: HostState = serde_json::from_str(json).expect("valid host IPC payload");
        assert_eq!(host.ack_event, 8);
        assert_eq!(host.cmd_result.as_ref().unwrap().seq, 2);
        assert_eq!(host.jobs[0].reps[0].match_index, 1);
        assert!(host.host_config.audio_only_game);

        let encoded = serde_json::to_string(&host).expect("host payload serializes");
        let decoded: HostState = serde_json::from_str(&encoded).expect("host payload round trips");
        assert_eq!(decoded, host);
    }
}
