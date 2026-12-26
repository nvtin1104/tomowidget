//! Hạn mức lấy từ CLI chính thức của công cụ, vì nhật ký trên máy không có phần trăm. CLI tự lo
//! đăng nhập và mạng; lệnh dùng ở đây chỉ hỏi số, không gửi tin nhắn nào nên không tốn token.

use super::source::{Limit, Tool};
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// Chưa có số thì hỏi lại sớm hơn, để vừa đăng nhập xong là thấy.
const RETRY: Duration = Duration::from_secs(60);
/// Khi người dùng đang thiết lập thì hỏi dày hơn trong chừng [`SETUP`].
const HURRY: Duration = Duration::from_secs(10);
const SETUP: Duration = Duration::from_secs(10 * 60);
const TIMEOUT: Duration = Duration::from_secs(45);
/// Hỏi hỏng liên tục quá chừng này thì số cũ không còn đáng tin.
const STALE: Duration = Duration::from_secs(30 * 60);
/// Không widget nào hỏi tới trong chừng này thì thôi gọi CLI.
const IDLE: Duration = Duration::from_secs(5);

const FIVE_HOURS: u64 = 300;
const WEEK: u64 = 7 * 1440;

const CLAUDE_REQUEST: &str = concat!(
    r#"{"type":"control_request","request_id":"tomowidget","#,
    r#""request":{"subtype":"get_usage","skip_behaviors":true}}"#,
    "\n"
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cli {
    Claude,
    Antigravity,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Loading,
    /// CLI chưa đăng nhập, hoặc đăng nhập kiểu không có hạn mức theo gói.
    NoPlan,
    /// CLI quá cũ, chưa có lệnh hỏi hạn mức.
    Outdated,
    Failed,
    Ready,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub status: Status,
    pub limits: Vec<Limit>,
}

impl Usage {
    const fn without(status: Status) -> Self {
        Self { status, limits: Vec::new() }
    }
}

struct State {
    usage: Usage,
    version: u64,
    wanted: Option<Instant>,
    found: Option<(Instant, bool)>,
    started: bool,
    /// Hỏi lại ngay ở lượt tới.
    again: bool,
    /// Lúc người dùng bắt đầu thiết lập.
    hurry: Option<Instant>,
}

const EMPTY: State = State {
    usage: Usage::without(Status::Loading),
    version: 0,
    wanted: None,
    found: None,
    started: false,
    again: false,
    hurry: None,
};

static STATES: [Mutex<State>; 2] = [Mutex::new(EMPTY), Mutex::new(EMPTY)];

impl Cli {
    /// CLI cho hạn mức của `tool`. Codex tự ghi ra tệp nên không cần.
    pub fn of(tool: Tool) -> Option<Self> {
        match tool {
            Tool::Claude => Some(Self::Claude),
            Tool::Antigravity => Some(Self::Antigravity),
            Tool::Codex => None,
        }
    }

    fn state(self) -> MutexGuard<'static, State> {
        STATES[self as usize].lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn usage(self) -> Usage {
        self.state().usage.clone()
    }

    /// Báo là có widget cần hạn mức. Trả về số hiện có và số phiên bản của nó.
    pub fn watch(self) -> (Usage, u64) {
        let mut state = self.state();
        state.wanted = Some(Instant::now());
        // Test không được chạy CLI thật của máy. Mỗi CLI một luồng để bên chậm không giữ bên kia.
        if !cfg!(test) && !state.started {
            state.started = true;
            std::thread::spawn(move || self.work());
        }
        (state.usage.clone(), state.version)
    }

    /// Người dùng đã bắt đầu thiết lập trong lần mở app này.
    pub fn in_setup(self) -> bool {
        self.state().hurry.is_some()
    }

    /// Hỏi lại ngay, và hỏi dày hơn trong ít phút tới.
    pub fn recheck(self) {
        let mut state = self.state();
        state.again = true;
        state.hurry = Some(Instant::now());
        state.found = None;
    }

    /// Máy có CLI hay không. Trang tùy chỉnh hỏi mỗi khung hình nên kết quả được nhớ vài giây.
    pub fn installed(self) -> bool {
        let mut state = self.state();
        match state.found {
            Some((at, found)) if at.elapsed() < Duration::from_secs(3) => found,
            _ => {
                let found = self.find().is_some();
                state.found = Some((Instant::now(), found));
                found
            }
        }
    }

    /// `agy` giải nén hàng chục MB mỗi lần chạy nên hỏi thưa hơn.
    fn every(self) -> Duration {
        Duration::from_secs(60 * [5, 10][self as usize])
    }

    pub fn find(self) -> Option<PathBuf> {
        // Kết quả test không được tùy vào máy có cài CLI hay không.
        if cfg!(test) {
            return None;
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs: Vec<_> = std::env::split_paths(&path).filter(|d| d.is_absolute()).collect();
        // Vừa cài xong thì PATH của app đang chạy chưa đổi, nên xem cả chỗ cài mặc định.
        if let Some(base) = directories::BaseDirs::new() {
            dirs.push(base.home_dir().join(".local/bin"));
            match self {
                Self::Claude if cfg!(windows) => dirs.push(base.data_dir().join("npm")),
                Self::Claude => dirs.push(base.home_dir().join(".npm-global/bin")),
                Self::Antigravity => {
                    dirs.push(base.data_local_dir().join("agy/bin"));
                    dirs.push(base.home_dir().join(".gemini/bin"));
                }
            }
            // App mở từ menu của desktop có thể có PATH rất ngắn.
            if !cfg!(windows) {
                dirs.extend(["/usr/local/bin", "/snap/bin"].map(PathBuf::from));
            }
        }
        self.find_in(&dirs)
    }

    fn find_in(self, dirs: &[PathBuf]) -> Option<PathBuf> {
        let names: &[&str] = match self {
            Self::Claude if cfg!(windows) => &["claude.exe", "claude.cmd"],
            Self::Antigravity if cfg!(windows) => &["agy.exe"],
            Self::Claude => &["claude"],
            Self::Antigravity => &["agy"],
        };
        dirs.iter()
            .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
            .find(|file| runnable(file))
    }

    fn work(self) {
        let mut asked: Option<Instant> = None;
        let mut answered: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let (wait, again) = {
                let mut state = self.state();
                if state.wanted.is_none_or(|at| at.elapsed() >= IDLE) {
                    continue;
                }
                let wait = match state.usage.status {
                    Status::Ready => self.every(),
                    _ if state.hurry.is_some_and(|at| at.elapsed() < SETUP) => HURRY,
                    _ => RETRY,
                };
                (wait, std::mem::take(&mut state.again))
            };
            if !again && asked.is_some_and(|at| at.elapsed() < wait) {
                continue;
            }
            // Chưa cài thì xem lại ngay lượt sau, vì chỉ là tìm tệp.
            let Some(exe) = self.find() else { continue };
            asked = Some(Instant::now());
            let new = self.ask(&exe).unwrap_or(Usage::without(Status::Failed));
            if new.status == Status::Failed && answered.is_some_and(|at| at.elapsed() < STALE) {
                continue;
            }
            if new.status == Status::Ready {
                answered = asked;
            }
            let mut state = self.state();
            if state.usage != new {
                state.usage = new;
                state.version += 1;
            }
        }
    }

    /// Chạy CLI một lần. `None` nếu không chạy được, quá giờ hoặc câu trả lời không hiểu được.
    fn ask(self, exe: &Path) -> Option<Usage> {
        let mut command = Command::new(exe);
        match self {
            Self::Claude => {
                command
                    .args(["-p", "--input-format", "stream-json", "--output-format", "stream-json"])
                    .args(["--verbose", "--no-session-persistence"])
                    // Bỏ qua hook, plugin và MCP của người dùng: ở đây chỉ cần hỏi số.
                    .args(["--setting-sources", "", "--strict-mcp-config"]);
                run(command, CLAUDE_REQUEST, claude)
            }
            Self::Antigravity => {
                // Mỗi lần chạy một tệp nhật ký, nên chỉ định chỗ để không chất đống.
                let log = std::env::temp_dir().join("tomowidget-agy.log");
                command.arg("--log-file").arg(&log).args(["usage", "--json"]);
                let usage = run(command, "", antigravity);
                let _ = std::fs::remove_file(log);
                usage
            }
        }
    }
}

#[cfg(windows)]
fn runnable(file: &Path) -> bool {
    file.is_file()
}

#[cfg(not(windows))]
fn runnable(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    file.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Chạy lệnh, gửi `request` rồi đưa từng dòng in ra cho `parse` đến khi có câu trả lời.
fn run(mut command: Command, request: &str, parse: fn(&[u8]) -> Option<Usage>) -> Option<Usage> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let (tx, rx) = mpsc::channel();
    let streams: [Option<Box<dyn Read + Send>>; 2] = [
        child.stdout.take().map(|s| Box::new(s) as _),
        child.stderr.take().map(|s| Box::new(s) as _),
    ];
    for stream in streams.into_iter().flatten() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
                // Vẫn đọc tiếp sau khi có câu trả lời, để CLI không bị nghẽn lúc thoát.
                if let Some(usage) = parse(&line) {
                    let _ = tx.send(usage);
                }
            }
        });
    }
    drop(tx);
    // Giữ stdin mở đến khi có câu trả lời: đóng sớm thì CLI có thể thoát lúc còn chờ mạng.
    let mut stdin = child.stdin.take();
    if request.is_empty() {
        stdin = None;
    } else if let Some(stdin) = &mut stdin {
        let _ = stdin.write_all(request.as_bytes()).and_then(|()| stdin.flush());
    }
    let usage = rx.recv_timeout(TIMEOUT).ok();
    drop(stdin);
    // Cho CLI tự dọn dẹp rồi mới buộc dừng.
    let end = Instant::now() + Duration::from_secs(5);
    while matches!(child.try_wait(), Ok(None)) {
        if usage.is_none() || Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    usage
}

// ---------------------------------------------------------------- Claude Code

#[derive(Deserialize)]
struct ClaudeLine {
    response: Option<Outer>,
}

#[derive(Deserialize)]
struct Outer {
    response: Option<Answer>,
}

#[derive(Deserialize)]
struct Answer {
    rate_limits_available: bool,
    rate_limits: Option<Windows>,
}

#[derive(Deserialize)]
struct Windows {
    five_hour: Option<Window>,
    seven_day: Option<Window>,
}

#[derive(Deserialize)]
struct Window {
    utilization: Option<f32>,
    resets_at: Option<jiff::Timestamp>,
}

fn claude(line: &[u8]) -> Option<Usage> {
    let answer = serde_json::from_slice::<ClaudeLine>(line).ok()?.response?.response?;
    if !answer.rate_limits_available {
        return Some(Usage::without(Status::NoPlan));
    }
    let Some(windows) = answer.rate_limits else { return Some(Usage::without(Status::Failed)) };
    let all = [(FIVE_HOURS, windows.five_hour), (WEEK, windows.seven_day)];
    Some(ready(all.into_iter().filter_map(|(minutes, window)| {
        let window = window?;
        let resets_at = window.resets_at.map_or(0, |at| at.as_second());
        Some(Limit { group: String::new(), minutes, used: window.utilization?, resets_at })
    })))
}

fn ready(limits: impl Iterator<Item = Limit>) -> Usage {
    let limits: Vec<_> = limits.collect();
    let status = if limits.is_empty() { Status::Failed } else { Status::Ready };
    Usage { status, limits }
}

// ---------------------------------------------------------------- Antigravity

#[derive(Deserialize)]
struct AgyLine {
    status: String,
    command: AgyCommand,
}

#[derive(Deserialize)]
struct AgyCommand {
    data: AgyData,
}

#[derive(Deserialize)]
struct AgyData {
    groups: Vec<AgyGroup>,
}

/// Các mô hình chia thành nhóm, mỗi nhóm một hạn mức riêng.
#[derive(Deserialize)]
struct AgyGroup {
    #[serde(default)]
    name: String,
    #[serde(default)]
    buckets: Vec<AgyBucket>,
}

#[derive(Deserialize)]
struct AgyBucket {
    window: Option<String>,
    remaining_fraction: Option<f32>,
    reset_time: Option<jiff::Timestamp>,
}

fn antigravity(line: &[u8]) -> Option<Usage> {
    let Ok(answer) = serde_json::from_slice::<AgyLine>(line) else {
        let text = String::from_utf8_lossy(line).to_lowercase();
        return if text.contains("please sign in") {
            Some(Usage::without(Status::NoPlan))
        } else if text.contains("unexpected argument \"usage\"") {
            Some(Usage::without(Status::Outdated))
        } else {
            None
        };
    };
    if answer.status != "SUCCESS" {
        return Some(Usage::without(Status::Failed));
    }
    let mut limits = Vec::new();
    for group in answer.command.data.groups {
        let name = group.name.trim();
        let name = name.strip_suffix(" models").or(name.strip_suffix(" Models")).unwrap_or(name);
        let name = name.replace(" and ", ", ");
        let from = limits.len();
        limits.extend(group.buckets.into_iter().filter_map(|b| {
            let minutes = match b.window.as_deref()? {
                "5h" => FIVE_HOURS,
                "weekly" => WEEK,
                _ => return None,
            };
            let used = ((1. - b.remaining_fraction?) * 100.).clamp(0., 100.);
            let resets_at = b.reset_time.map_or(0, |at| at.as_second());
            Some(Limit { group: name.clone(), minutes, used, resets_at })
        }));
        limits[from..].sort_by_key(|l| l.minutes);
    }
    Some(ready(limits.into_iter()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::usage::source::tests::Temp;

    fn answer(available: bool, limits: &str) -> String {
        format!(
            r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"tomowidget","response":{{"session":{{"total_cost_usd":0}},"subscription_type":null,"rate_limits_available":{available},"rate_limits":{limits},"behaviors":null}}}}}}"#
        )
    }

    fn limit(group: &str, minutes: u64, used: f32, resets_at: i64) -> Limit {
        Limit { group: group.into(), minutes, used, resets_at }
    }

    #[test]
    fn claude_reports_both_windows() {
        let text = answer(
            true,
            r#"{"five_hour":{"utilization":24,"utilization_precise":24.4,"resets_at":"1970-01-01T01:00:00.5+00:00"},"seven_day":{"utilization":41,"resets_at":"1970-01-02T00:00:00Z"},"seven_day_opus":null}"#,
        );
        let usage = claude(text.as_bytes()).unwrap();
        assert_eq!(usage.status, Status::Ready);
        assert_eq!(usage.limits, [limit("", 300, 24., 3600), limit("", 10080, 41., 86400)]);
        // Cửa sổ chưa bắt đầu thì chưa có giờ đặt lại.
        let idle = answer(true, r#"{"five_hour":{"utilization":0,"resets_at":null}}"#);
        assert_eq!(claude(idle.as_bytes()).unwrap().limits, [limit("", 300, 0., 0)]);
    }

    #[test]
    fn claude_tells_a_missing_plan_from_a_failure() {
        let status = |text: &str| claude(text.as_bytes()).map(|u| u.status);
        assert_eq!(status(&answer(false, "null")), Some(Status::NoPlan));
        assert_eq!(status(&answer(true, "null")), Some(Status::Failed));
        assert_eq!(status(&answer(true, "{}")), Some(Status::Failed));
        for text in ["", "?", "{}", r#"{"type":"system","subtype":"init"}"#] {
            assert_eq!(status(text), None);
        }
    }

    #[test]
    fn antigravity_reports_each_group() {
        let text = r#"{"status":"SUCCESS","response":"x","command":{"name":"usage","data":{"groups":[
            {"name":"Gemini Models","buckets":[
                {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.75,"reset_time":"1970-01-02T00:00:00Z"},
                {"id":"gemini-5h","window":"5h","remaining_fraction":0.5,"reset_time":"1970-01-01T01:00:00Z"},
                {"id":"gemini-new","window":"daily","remaining_fraction":0.5}]},
            {"name":"Claude and GPT models","buckets":[{"id":"3p-5h","window":"5h","remaining_fraction":1}]}]}}}"#;
        let usage = antigravity(text.as_bytes()).unwrap();
        assert_eq!(usage.status, Status::Ready);
        assert_eq!(
            usage.limits,
            [
                limit("Gemini", 300, 50., 3600),
                limit("Gemini", 10080, 25., 86400),
                limit("Claude, GPT", 300, 0., 0),
            ]
        );
        for (text, status) in [
            ("Error: Please sign in first", Some(Status::NoPlan)),
            ("error: unexpected argument \"usage\" found", Some(Status::Outdated)),
            (r#"{"status":"ERROR","command":{"data":{"groups":[]}}}"#, Some(Status::Failed)),
            ("đang khởi động", None),
        ] {
            assert_eq!(antigravity(text.as_bytes()).map(|u| u.status), status, "{text}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn finds_the_cli_and_survives_a_broken_one() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Temp::new("cli");
        let dirs = [dir.0.join("none"), dir.0.clone()];
        dir.append("claude", "#!/bin/sh\necho hỏng\nexit 1\n");
        let exe = dir.0.join("claude");
        assert_eq!(Cli::Claude.find_in(&dirs), None, "chưa có quyền chạy");
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(Cli::Claude.find_in(&dirs).as_ref(), Some(&exe));
        assert_eq!(Cli::Claude.ask(&exe), None);
        // Lệnh cat chỉ xong khi stdin đóng, tức là sau khi app đã nhận câu trả lời.
        let reply = answer(false, "null");
        let script = format!("#!/bin/sh\nread q\necho '{reply}'\ncat >/dev/null\n");
        std::fs::write(&exe, script).unwrap();
        assert_eq!(Cli::Claude.ask(&exe).unwrap().status, Status::NoPlan);
    }

    #[cfg(windows)]
    #[test]
    fn finds_the_cli_and_survives_a_broken_one() {
        let dir = Temp::new("cli");
        let dirs = [dir.0.join("none"), dir.0.clone()];
        assert_eq!(Cli::Claude.find_in(&dirs), None);
        dir.append("claude.cmd", "@echo off\r\necho hỏng\r\nexit /b 1\r\n");
        let exe = Cli::Claude.find_in(&dirs).unwrap();
        assert_eq!(Cli::Claude.ask(&exe), None);
        // Bản cài qua npm là tệp .cmd. Lệnh thứ hai chỉ xong khi stdin đóng, tức là sau khi app
        // đã nhận câu trả lời.
        std::fs::write(dir.0.join("reply.txt"), answer(false, "null") + "\n").unwrap();
        let script = "@echo off\r\nset /p q=\r\nif defined q type \"%~dp0reply.txt\"\r\n\
                      findstr x >nul\r\n";
        std::fs::write(&exe, script).unwrap();
        assert_eq!(Cli::Claude.ask(&exe).unwrap().status, Status::NoPlan);
    }
}
