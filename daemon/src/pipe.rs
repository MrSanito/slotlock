use crate::config::Config;
use crate::stats::PeriodStatsSummary;
use crate::win::{to_wide_null, OpenWindowDto, RunningApp};
use serde::{Deserialize, Serialize};
use std::io::{self, BufReader, Read, Write};
use std::sync::mpsc::{self, Sender};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};

pub const PIPE_NAME: &str = r"\\.\pipe\slotlock";
const MAX_NATIVE_MSG_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PipeRequest {
    Hello {
        #[serde(default)]
        client: Option<String>,
    },
    GetState,
    Event {
        event: String,
        #[serde(default)]
        count: Option<u32>,
    },
    GetConfig,
    SetConfig {
        config: Config,
    },
    ListRunningApps,
    ListOpenWindows,
    QueryStats {
        #[serde(default = "default_granularity")]
        granularity: String,
        #[serde(default)]
        offset: i32,
    },
    ExportBackup,
    ToggleSession,
    StartSession {
        #[serde(default)]
        profile_id: Option<String>,
        #[serde(default)]
        keep_hwnds: Vec<isize>,
        #[serde(default)]
        allow_apps_once: Vec<String>,
        #[serde(default)]
        flow_minutes: Option<u32>,
        #[serde(default)]
        strict_allowed_only: bool,
    },
    PauseFlow,
    ResumeFlow,
    ResetFlow,
    StartBreak {
        #[serde(default)]
        break_minutes: Option<u32>,
    },
    SkipBreak,
    EndSession,
    ForceEndSession,
    CancelCountdown,
    SwitchProfile {
        profile_id: String,
    },
    SetAutostart {
        enabled: bool,
    },
}

fn default_granularity() -> String {
    "week".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedFlowApp {
    pub exe_name: String,
    pub exe_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompletedFlowSummary {
    pub flow_id: String,
    pub profile_id: String,
    pub profile_name: String,
    pub started_at: u64,
    pub ended_at: u64,
    pub duration_secs: u64,
    pub planned_secs: u64,
    pub completed: bool,
    pub apps_used: Vec<CompletedFlowApp>,
    pub blocks_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonStatePayload {
    pub session_active: bool,
    pub mode: String,
    pub flow_phase: String,
    pub profile_id: String,
    pub profile_name: String,
    pub max_tabs: Option<u32>,
    pub max_windows: Option<u32>,
    pub cooldown_minutes: u32,
    pub flow_minutes: u32,
    pub break_minutes: u32,
    pub flow_remaining_secs: Option<u64>,
    pub flow_elapsed_secs: u64,
    pub flow_planned_secs: u64,
    pub flow_cycle_count: u32,
    pub countdown_remaining_secs: Option<u64>,
    pub pending_config_remaining_secs: Option<u64>,
    pub dry_run: bool,
    pub autostart: bool,
    pub active_slots: Vec<ActiveSlotStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_schedule_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_completed_summary: Option<CompletedFlowSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveSlotStatus {
    pub slot_name: String,
    pub allowed_apps: Vec<String>,
    pub max_windows: u32,
    pub max_tabs: Option<u32>,
    pub occupied_by: Option<String>,
    pub open_windows: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PipeResponse {
    State {
        #[serde(flatten)]
        state: DaemonStatePayload,
    },
    Config {
        config: Config,
    },
    RunningApps {
        apps: Vec<RunningApp>,
    },
    OpenWindows {
        windows: Vec<OpenWindowDto>,
    },
    PeriodStats {
        summary: PeriodStatsSummary,
    },
    Backup {
        csv_path: String,
        json_path: String,
    },
    Result {
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        cooldown_started: Option<bool>,
        message: String,
    },
    Ack {
        ok: bool,
    },
    Error {
        message: String,
    },
}

pub enum PipeCommand {
    Request {
        req: PipeRequest,
        reply: Sender<PipeResponse>,
    },
}

struct PipeServerConn {
    raw_handle: isize,
}

impl PipeServerConn {
    fn handle(&self) -> HANDLE {
        HANDLE(self.raw_handle as *mut core::ffi::c_void)
    }

    fn read_line(&mut self) -> io::Result<Option<String>> {
        let mut buf = Vec::with_capacity(512);
        let mut byte = [0u8; 1];
        loop {
            let mut read = 0u32;
            let ok = unsafe { ReadFile(self.handle(), Some(&mut byte), Some(&mut read), None) };
            if ok.is_err() || read == 0 {
                if buf.is_empty() {
                    return Ok(None);
                }
                break;
            }
            if byte[0] == b'\n' {
                break;
            }
            if buf.len() >= MAX_NATIVE_MSG_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "pipe request exceeds maximum size",
                ));
            }
            buf.push(byte[0]);
        }
        let line = String::from_utf8_lossy(&buf).trim().to_string();
        if line.is_empty() {
            Ok(None)
        } else {
            Ok(Some(line))
        }
    }

    fn write_line(&mut self, line: &str) -> io::Result<()> {
        let data = format!("{}\n", line);
        let bytes = data.as_bytes();
        let mut written = 0u32;
        while (written as usize) < bytes.len() {
            let mut chunk = 0u32;
            unsafe {
                WriteFile(
                    self.handle(),
                    Some(&bytes[written as usize..]),
                    Some(&mut chunk),
                    None,
                )
                .map_err(|e| io::Error::new(io::ErrorKind::BrokenPipe, e.to_string()))?;
            }
            if chunk == 0 {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "pipe write zero"));
            }
            written += chunk;
        }
        unsafe {
            let _ = FlushFileBuffers(self.handle());
        }
        Ok(())
    }
}

impl Drop for PipeServerConn {
    fn drop(&mut self) {
        unsafe {
            let _ = DisconnectNamedPipe(self.handle());
            let _ = CloseHandle(self.handle());
        }
    }
}

pub fn spawn_pipe_server(cmd_tx: Sender<PipeCommand>) {
    std::thread::Builder::new()
        .name("slotlock-pipe".to_string())
        .spawn(move || {
            let wide_name = to_wide_null(PIPE_NAME);
            loop {
                let handle = unsafe {
                    CreateNamedPipeW(
                        PCWSTR(wide_name.as_ptr()),
                        PIPE_ACCESS_DUPLEX,
                        PIPE_TYPE_BYTE
                            | PIPE_READMODE_BYTE
                            | PIPE_WAIT
                            | PIPE_REJECT_REMOTE_CLIENTS,
                        PIPE_UNLIMITED_INSTANCES,
                        64 * 1024,
                        64 * 1024,
                        0,
                        None,
                    )
                };
                if handle == INVALID_HANDLE_VALUE {
                    crate::log::error("pipe_create_failed", None, "CreateNamedPipeW returned invalid handle");
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    continue;
                }

                let connected = unsafe { ConnectNamedPipe(handle, None) };
                if connected.is_err() {
                    let err = std::io::Error::last_os_error();
                    // ERROR_PIPE_CONNECTED (535) means client connected between Create and Connect
                    if err.raw_os_error() != Some(535) {
                        unsafe {
                            let _ = CloseHandle(handle);
                        }
                        continue;
                    }
                }

                let tx = cmd_tx.clone();
                let mut conn = PipeServerConn {
                    raw_handle: handle.0 as isize,
                };
                std::thread::spawn(move || {
                    while let Ok(Some(line)) = conn.read_line() {
                        let resp = match serde_json::from_str::<PipeRequest>(&line) {
                            Ok(req) => {
                                let (reply_tx, reply_rx) = mpsc::channel();
                                if tx
                                    .send(PipeCommand::Request {
                                        req,
                                        reply: reply_tx,
                                    })
                                    .is_err()
                                {
                                    PipeResponse::Error {
                                        message: "daemon shutting down".to_string(),
                                    }
                                } else {
                                    reply_rx.recv().unwrap_or_else(|_| PipeResponse::Error {
                                        message: "daemon dropped request".to_string(),
                                    })
                                }
                            }
                            Err(e) => PipeResponse::Error {
                                message: format!("invalid request JSON: {}", e),
                            },
                        };
                        let Ok(out) = serde_json::to_string(&resp) else {
                            break;
                        };
                        if conn.write_line(&out).is_err() {
                            break;
                        }
                    }
                });
            }
        })
        .expect("failed to spawn pipe server thread");
}

struct PipeClient {
    handle: HANDLE,
}

impl PipeClient {
    fn connect(name: &str) -> io::Result<Self> {
        let wide = to_wide_null(name);
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .map_err(|e| io::Error::new(io::ErrorKind::NotConnected, e.to_string()))?
        };
        Ok(Self { handle })
    }

    fn exchange_line(&mut self, line: &str) -> io::Result<String> {
        let data = format!("{}\n", line.trim());
        let bytes = data.as_bytes();
        let mut written = 0u32;
        while (written as usize) < bytes.len() {
            let mut chunk = 0u32;
            unsafe {
                WriteFile(
                    self.handle,
                    Some(&bytes[written as usize..]),
                    Some(&mut chunk),
                    None,
                )
                .map_err(|e| io::Error::new(io::ErrorKind::BrokenPipe, e.to_string()))?;
            }
            if chunk == 0 {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "write zero"));
            }
            written += chunk;
        }
        unsafe {
            let _ = FlushFileBuffers(self.handle);
        }

        let mut buf = Vec::with_capacity(512);
        let mut byte = [0u8; 1];
        loop {
            let mut read = 0u32;
            let ok = unsafe { ReadFile(self.handle, Some(&mut byte), Some(&mut read), None) };
            if ok.is_err() || read == 0 {
                break;
            }
            if byte[0] == b'\n' {
                break;
            }
            if buf.len() >= MAX_NATIVE_MSG_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "pipe request exceeds maximum size",
                ));
            }
            buf.push(byte[0]);
        }
        Ok(String::from_utf8_lossy(&buf).trim().to_string())
    }
}

impl Drop for PipeClient {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

pub fn read_native_frame<R: Read>(reader: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes(len_buf) as usize;
    if len > MAX_NATIVE_MSG_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("native frame {} bytes exceeds maximum", len),
        ));
    }
    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    Ok(Some(payload))
}

pub fn write_native_frame<W: Write>(writer: &mut W, payload: &[u8]) -> io::Result<()> {
    let len = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frame too large"))?;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(payload)?;
    writer.flush()
}

/// Runs `--native-host` relay mode (Build Plan §4): reads 4-byte length-prefixed JSON from stdin,
/// forwards over the daemon named pipe, and writes 4-byte length-prefixed JSON replies to stdout.
pub fn run_native_host() -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let mut client: Option<PipeClient> = None;

    while let Ok(Some(payload)) = read_native_frame(&mut reader) {
        let msg = String::from_utf8_lossy(&payload).trim().to_string();
        if msg.is_empty() {
            continue;
        }
        if client.is_none() {
            client = PipeClient::connect(PIPE_NAME).ok();
        }

        let reply = match client.as_mut() {
            Some(c) => match c.exchange_line(&msg) {
                Ok(resp) if !resp.is_empty() => resp,
                _ => {
                    client = PipeClient::connect(PIPE_NAME).ok();
                    match client.as_mut().and_then(|c2| c2.exchange_line(&msg).ok()) {
                        Some(resp) if !resp.is_empty() => resp,
                        _ => serde_json::to_string(&PipeResponse::Error {
                            message: "slotlock daemon unavailable".to_string(),
                        })
                        .unwrap(),
                    }
                }
            },
            None => serde_json::to_string(&PipeResponse::Error {
                message: "slotlock daemon unavailable".to_string(),
            })
            .unwrap(),
        };

        if write_native_frame(&mut writer, reply.as_bytes()).is_err() {
            break;
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn native_frame_roundtrip_and_eof() {
        let mut buf = Vec::new();
        let msg = br#"{"type":"get_state"}"#;
        write_native_frame(&mut buf, msg).expect("write frame");

        let mut cursor = Cursor::new(buf);
        let decoded = read_native_frame(&mut cursor)
            .expect("read frame")
            .expect("some frame");
        assert_eq!(decoded, msg);
        assert!(read_native_frame(&mut cursor).expect("eof").is_none());
    }

    #[test]
    fn parses_pipe_requests_from_json() {
        let req: PipeRequest = serde_json::from_str(r#"{"type":"hello","client":"extension"}"#)
            .expect("parse hello");
        assert!(matches!(req, PipeRequest::Hello { client: Some(ref c) } if c == "extension"));

        let req2: PipeRequest =
            serde_json::from_str(r#"{"type":"switch_profile","profile_id":"research"}"#)
                .expect("parse switch");
        assert!(matches!(req2, PipeRequest::SwitchProfile { ref profile_id } if profile_id == "research"));

        let req3: PipeRequest =
            serde_json::from_str(r#"{"type":"start_session"}"#).expect("parse minimal start");
        assert!(matches!(
            req3,
            PipeRequest::StartSession {
                profile_id: None,
                ref keep_hwnds,
                ref allow_apps_once,
                flow_minutes: None,
                strict_allowed_only: false,
            } if keep_hwnds.is_empty() && allow_apps_once.is_empty()
        ));

        let req4: PipeRequest = serde_json::from_str(
            r#"{"type":"start_session","profile_id":"focus","keep_hwnds":[101,202],"allow_apps_once":["Discord.exe"],"flow_minutes":25,"strict_allowed_only":true}"#,
        )
        .expect("parse picker start");
        assert!(matches!(
            req4,
            PipeRequest::StartSession {
                profile_id: Some(ref p),
                ref keep_hwnds,
                ref allow_apps_once,
                flow_minutes: Some(25),
                strict_allowed_only: true,
            } if p == "focus" && keep_hwnds == &[101, 202] && allow_apps_once == &["Discord.exe"]
        ));

        let req5: PipeRequest =
            serde_json::from_str(r#"{"type":"list_open_windows"}"#).expect("parse list windows");
        assert!(matches!(req5, PipeRequest::ListOpenWindows));

        let req6: PipeRequest =
            serde_json::from_str(r#"{"type":"force_end_session"}"#).expect("parse force end");
        assert!(matches!(req6, PipeRequest::ForceEndSession));
    }

    #[test]
    fn named_pipe_server_client_roundtrip() {
        let pipe_name = format!(r"\\.\pipe\slotlock_test_{}", std::process::id());
        let wide_name = to_wide_null(&pipe_name);
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide_name.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                4096,
                4096,
                0,
                None,
            )
        };
        assert_ne!(handle, INVALID_HANDLE_VALUE);
        let raw = handle.0 as isize;

        let server = std::thread::spawn(move || {
            let h = HANDLE(raw as *mut core::ffi::c_void);
            unsafe {
                let _ = ConnectNamedPipe(h, None);
            }
            let mut conn = PipeServerConn { raw_handle: raw };
            let line = conn.read_line().expect("read").expect("line");
            assert_eq!(line, r#"{"type":"get_state"}"#);
            conn.write_line(r#"{"type":"ack","ok":true}"#).expect("write");
        });

        let mut client = PipeClient::connect(&pipe_name).expect("connect");
        let reply = client
            .exchange_line(r#"{"type":"get_state"}"#)
            .expect("exchange");
        assert_eq!(reply, r#"{"type":"ack","ok":true}"#);
        server.join().expect("server join");
    }

    #[test]
    fn read_native_frame_rejects_oversized_payload() {
        let oversized = (MAX_NATIVE_MSG_BYTES as u32) + 1;
        let mut cursor = Cursor::new(oversized.to_le_bytes().to_vec());
        let err = read_native_frame(&mut cursor).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}
