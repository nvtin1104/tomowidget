//! Đường hầm của Cloudflare, để máy ở mạng khác vào được trang web của máy này.
//!
//! App không tự nói chuyện với Cloudflare mà chạy `cloudflared`, công cụ của chính họ, ở chế độ
//! không cần tài khoản: mỗi lần mở được một địa chỉ https ngẫu nhiên, đóng là mất. File đi qua máy
//! chủ của họ và được giải mã ở đó, nên đường này chỉ mở khi người dùng tự bấm.

use super::hub::Snag;
use crate::config;
use crate::widget::music::web::Client;
use crate::widget::usage::setup;
use serde::Deserialize;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Quá chừng này mà chưa thông thì thôi. Đo được từ 6 đến 38 giây.
const PATIENCE: Duration = Duration::from_secs(90);
/// Đang thông mà đứt lâu hơn chừng này thì địa chỉ cũ coi như đã mất.
const LOST: Duration = Duration::from_secs(90);
const TURN: Duration = Duration::from_millis(100);
/// Hỏi thăm `cloudflared` lúc đang mở và khi đã thông.
const OFTEN: Duration = Duration::from_millis(400);
const SELDOM: Duration = Duration::from_secs(5);
/// Không hỏi được địa chỉ mới đã có tên hay chưa thì đợi chừng này rồi cứ dùng.
const BLIND: Duration = Duration::from_secs(15);

/// Mọi địa chỉ loại này đều nằm dưới tên miền này.
const HOME: &str = ".trycloudflare.com";
pub const TERMS: &str = "https://www.cloudflare.com/website-terms/";

#[cfg(windows)]
pub const INSTALL: &str = "winget install --id Cloudflare.cloudflared --exact";
#[cfg(all(not(windows), not(target_arch = "aarch64")))]
pub const INSTALL: &str = "curl -fL --create-dirs -o ~/.local/bin/cloudflared https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-amd64 && chmod +x ~/.local/bin/cloudflared";
#[cfg(all(not(windows), target_arch = "aarch64"))]
pub const INSTALL: &str = "curl -fL --create-dirs -o ~/.local/bin/cloudflared https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-arm64 && chmod +x ~/.local/bin/cloudflared";

/// Mở cửa sổ lệnh để cài, người dùng theo dõi và trả lời ở đó.
pub fn install() {
    if let Err(e) = setup::launch(INSTALL) {
        eprintln!("không mở được cửa sổ lệnh: {e}");
    }
}

/// `cloudflared` đã cài ở máy này.
pub fn find() -> Option<PathBuf> {
    // Kết quả test không được tùy vào máy có cài hay không.
    if cfg!(test) {
        return None;
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<_> = std::env::split_paths(&path).filter(|d| d.is_absolute()).collect();
    // Vừa cài xong thì PATH của app đang chạy chưa đổi, nên xem cả những chỗ cài mặc định.
    if cfg!(windows) {
        for base in ["ProgramFiles(x86)", "ProgramFiles"] {
            dirs.extend(std::env::var_os(base).map(|base| Path::new(&base).join("cloudflared")));
        }
        if let Some(base) = directories::BaseDirs::new() {
            let winget = base.data_local_dir().join("Microsoft/WinGet");
            dirs.push(winget.join("Links"));
            let packages = std::fs::read_dir(winget.join("Packages")).into_iter().flatten();
            let own = |name: &str| name.starts_with("Cloudflare.cloudflared_");
            dirs.extend(
                packages
                    .flatten()
                    .filter(|one| own(&one.file_name().to_string_lossy()))
                    .map(|one| one.path()),
            );
        }
    } else {
        dirs.extend(directories::BaseDirs::new().map(|base| base.home_dir().join(".local/bin")));
        dirs.extend(["/usr/local/bin", "/snap/bin"].map(PathBuf::from));
    }
    let name = if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" };
    dirs.into_iter().map(|dir| dir.join(name)).find(|file| runnable(file))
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

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Vào được ở tên miền này.
    Open(String),
    Failed(Snag),
}

/// Một đường hầm. Bỏ nó đi là đóng.
pub struct Tunnel {
    halt: Arc<AtomicBool>,
}

impl Tunnel {
    /// Mở đường tới cổng `port` của máy này. `tell` được gọi từ luồng khác.
    pub fn start(exe: PathBuf, port: u16, tell: impl Fn(Step) + Send + 'static) -> Self {
        let halt = Arc::new(AtomicBool::new(false));
        let stop = halt.clone();
        std::thread::spawn(move || {
            // Trên Linux, hệ thống tắt `cloudflared` khi luồng đã mở nó kết thúc, nên luồng này
            // phải sống lâu bằng đường hầm.
            let told = match Run::launch(&exe, port) {
                Ok(mut run) => run.watch(&stop, &known, &tell),
                Err(e) => {
                    eprintln!("không chạy được {}: {e}", exe.display());
                    Some(Snag::Broken)
                }
            };
            if let Some(snag) = told.filter(|_| !stop.load(Relaxed)) {
                tell(Step::Failed(snag));
            }
        });
        Self { halt }
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.halt.store(true, Relaxed);
    }
}

/// `cloudflared` đang chạy.
struct Run {
    child: Child,
    /// Nơi nó trả lời về tình trạng của mình, chỉ trong máy này.
    metrics: SocketAddr,
    /// Những dòng báo lỗi gần nhất.
    log: Arc<Mutex<Vec<String>>>,
    _leash: Leash,
}

impl Run {
    fn launch(exe: &Path, port: u16) -> io::Result<Self> {
        // Có sẵn file cấu hình của người dùng thì chế độ này không chạy, nên đưa một file riêng.
        let settings = config::path().with_file_name("cloudflared.yml");
        if let Some(folder) = settings.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(&settings, "no-autoupdate: true\n")?;
        // Hệ thống chọn cho một cổng trống, trả lại rồi `cloudflared` dùng ngay.
        let metrics = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?;
        let mut command = Command::new(exe);
        command
            .arg("tunnel")
            .arg("--config")
            .arg(settings)
            .args(["--no-autoupdate", "--protocol", "auto", "--grace-period", "1s"])
            .args(["--metrics", &metrics.to_string()])
            .args(["--url", &format!("http://127.0.0.1:{port}")]);
        // Biến môi trường của một đường hầm khác không được lẫn vào đây.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("TUNNEL_") {
                command.env_remove(name);
            }
        }
        Self::spawn(command, metrics)
    }

    fn spawn(mut command: Command, metrics: SocketAddr) -> io::Result<Self> {
        tie(&mut command);
        let mut child = command
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let leash = Leash::new(&child);
        let log = Arc::<Mutex<Vec<String>>>::default();
        if let Some(stream) = child.stderr.take() {
            let log = log.clone();
            // Đọc cho tới khi nó tắt, kẻo nó nghẽn vì không ghi thêm được.
            std::thread::spawn(move || {
                for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
                    let line = String::from_utf8_lossy(&line).into_owned();
                    if !line.contains(" INF ") {
                        let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
                        if log.len() >= 20 {
                            log.remove(0);
                        }
                        log.push(line);
                    }
                }
            });
        }
        Ok(Self { child, metrics, log, _leash: leash })
    }

    /// Theo dõi tới khi bị đóng hoặc hỏng. Trả về lý do hỏng.
    fn watch(
        &mut self,
        halt: &AtomicBool,
        known: &dyn Fn(&str) -> Option<bool>,
        tell: &dyn Fn(Step),
    ) -> Option<Snag> {
        let began = Instant::now();
        let mut host: Option<(String, Instant)> = None;
        // Lần cuối thấy đường còn thông.
        let mut open: Option<Instant> = None;
        let mut asked: Option<Instant> = None;
        while !halt.load(Relaxed) {
            if !matches!(self.child.try_wait(), Ok(None)) {
                // Đợi một nhịp cho luồng kia đọc nốt lời báo lỗi.
                std::thread::sleep(TURN);
                return Some(self.why());
            }
            let pause = if open.is_some() { SELDOM } else { OFTEN };
            if asked.is_some_and(|at| at.elapsed() < pause) {
                std::thread::sleep(TURN);
                continue;
            }
            let ready = self.ask("/ready").is_some();
            if host.is_none() {
                host = self.host().map(|host| (host, Instant::now()));
            }
            match (&host, &mut open) {
                (_, Some(last)) if ready => *last = Instant::now(),
                (_, Some(last)) if last.elapsed() > LOST => return Some(Snag::Offline),
                (Some((name, since)), None) if ready && began.elapsed() < PATIENCE => {
                    // Tên mới cần ít giây mới có mặt trong DNS. Điện thoại hỏi sớm quá thì nhận câu
                    // "không có", và còn nhớ câu đó một lúc.
                    let there = known(name).unwrap_or_else(|| since.elapsed() > BLIND);
                    if there && !halt.load(Relaxed) {
                        tell(Step::Open(name.clone()));
                        open = Some(Instant::now());
                    }
                }
                (_, None) if began.elapsed() > PATIENCE => return Some(self.why()),
                _ => {}
            }
            asked = Some(Instant::now());
        }
        None
    }

    fn why(&self) -> Snag {
        let log = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        log.iter().for_each(|line| eprintln!("cloudflared: {line}"));
        reason(&log)
    }

    /// Tên miền vừa được cấp.
    fn host(&self) -> Option<String> {
        #[derive(Deserialize)]
        struct Named {
            hostname: String,
        }
        let Named { hostname } = serde_json::from_str(&self.ask("/quicktunnel")?).ok()?;
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "-.".contains(c);
        (hostname.ends_with(HOME) && hostname.chars().all(plain)).then_some(hostname)
    }

    /// Hỏi chính `cloudflared`. `None` là chưa trả lời, hoặc trả lời là chưa xong.
    fn ask(&self, path: &str) -> Option<String> {
        let limit = Duration::from_millis(500);
        let mut line = TcpStream::connect_timeout(&self.metrics, limit).ok()?;
        line.set_read_timeout(Some(limit)).ok()?;
        let words = format!("GET {path} HTTP/1.0\r\nHost: localhost\r\n\r\n");
        line.write_all(words.as_bytes()).ok()?;
        let mut answer = String::new();
        line.take(16 << 10).read_to_string(&mut answer).ok()?;
        let (head, body) = answer.split_once("\r\n\r\n")?;
        (head.split(' ').nth(1) == Some("200")).then(|| body.to_owned())
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Đoán lý do từ những gì `cloudflared` kêu.
fn reason(log: &[String]) -> Snag {
    let has = |text: &str| log.iter().any(|line| line.contains(text));
    if has("provisioning failed") || has("429") {
        Snag::Busy
    } else if has("failed to request quick Tunnel")
        || has("no such host")
        || has("dial tcp")
        || has("timeout")
    {
        Snag::Offline
    } else {
        Snag::Broken
    }
}

/// Tên này đã có trong DNS chưa. `None` là không hỏi được.
///
/// Hỏi thẳng những máy giữ tên miền này. Mọi nơi khác đều nhớ câu trả lời "không có" cả phút, nên hỏi
/// sớm một chút là phải đợi hết phút đó, và điện thoại hỏi sau cũng nhận lại đúng câu ấy.
fn known(host: &str) -> Option<bool> {
    static KEEPERS: Mutex<Vec<SocketAddr>> = Mutex::new(Vec::new());
    let mut keepers = KEEPERS.lock().unwrap_or_else(PoisonError::into_inner);
    if keepers.is_empty() {
        *keepers = find_keepers()?;
    }
    agreed(keepers.iter().map(|&at| ask_keeper(at, host)))
}

/// Máy nào cũng thấy thì mới tính là có. Máy không trả lời thì bỏ qua.
fn agreed(answers: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    answers.flatten().reduce(|a, b| a && b)
}

/// Địa chỉ của những máy giữ tên miền này. Câu hỏi này lúc nào cũng có trả lời nên hỏi đâu cũng được.
fn find_keepers() -> Option<Vec<SocketAddr>> {
    let client = Client::accepting(Duration::from_secs(3), "application/dns-json").ok()?;
    let url = format!("https://cloudflare-dns.com/dns-query?type=NS&name={}", &HOME[1..]);
    let (_, _, body) = client.get(&url).ok().filter(|(code, ..)| *code == 200)?;
    let v4 = |name: String| (name, 53).to_socket_addrs().ok()?.find(SocketAddr::is_ipv4);
    Some(keeper_names(&body)?.into_iter().take(3).filter_map(v4).collect())
}

fn keeper_names(body: &str) -> Option<Vec<String>> {
    #[derive(Deserialize)]
    struct Reply {
        #[serde(rename = "Answer")]
        answer: Vec<Row>,
    }
    #[derive(Deserialize)]
    struct Row {
        data: String,
    }
    let Reply { answer } = serde_json::from_str(body).ok()?;
    let names = answer.into_iter().map(|row| row.data.trim_end_matches('.').to_owned());
    Some(names.filter(|name| name.ends_with(".ns.cloudflare.com")).collect())
}

fn ask_keeper(at: SocketAddr, host: &str) -> Option<bool> {
    let line = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    line.connect(at).ok()?;
    line.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    let mut id = [0; 2];
    getrandom::fill(&mut id).ok()?;
    line.send(&question(id, host)).ok()?;
    let mut answer = [0; 1500];
    let size = line.recv(&mut answer).ok()?;
    answered(id, &answer[..size])
}

/// Câu hỏi DNS: tên này có địa chỉ IPv4 nào không.
fn question(id: [u8; 2], host: &str) -> Vec<u8> {
    let mut all = vec![id[0], id[1], 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in host.split('.') {
        all.push(part.len() as u8);
        all.extend(part.as_bytes());
    }
    all.extend([0, 0, 1, 0, 1]);
    all
}

/// Chỉ tin máy tự nhận là đang giữ tên miền: có bộ phát Wi-Fi chặn câu hỏi lại rồi trả lời thay.
fn answered(id: [u8; 2], answer: &[u8]) -> Option<bool> {
    let head = answer.first_chunk::<12>()?;
    let own = head[..2] == id && head[2] & 0x84 == 0x84;
    match head[3] & 0xf {
        0 if own => Some(head[6..8] != [0, 0]),
        3 if own => Some(false),
        _ => None,
    }
}

// ---------------------------------------------------------------- app tắt thì nó tắt theo

/// Dây buộc `cloudflared` vào app: app tắt, kể cả vì lỗi, thì hệ thống tắt nó.
#[cfg(windows)]
struct Leash(Option<windows::Win32::Foundation::HANDLE>);

#[cfg(windows)]
impl Leash {
    fn new(child: &Child) -> Self {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        let Ok(job) = (unsafe { CreateJobObjectW(None, None) }) else { return Self(None) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of_val(&limits) as u32;
        let limits = (&raw const limits).cast();
        unsafe {
            let _ = SetInformationJobObject(job, JobObjectExtendedLimitInformation, limits, size);
            let _ = AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()));
        }
        Self(Some(job))
    }
}

#[cfg(windows)]
impl Drop for Leash {
    fn drop(&mut self) {
        if let Some(job) = self.0.take() {
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(job) };
        }
    }
}

#[cfg(windows)]
fn tie(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
struct Leash;

#[cfg(not(windows))]
impl Leash {
    fn new(_: &Child) -> Self {
        Self
    }
}

#[cfg(not(windows))]
fn tie(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // Giữa fork và exec chỉ được gọi những hàm an toàn với tín hiệu, và prctl là một trong số đó.
    unsafe {
        command.pre_exec(|| {
            let killed = libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as libc::c_ulong);
            if killed == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// Một chương trình chỉ ngồi yên, thay cho `cloudflared`.
    fn idle() -> Command {
        let mut command;
        if cfg!(windows) {
            command = Command::new("ping");
            command.args(["-n", "60", "127.0.0.1"]);
        } else {
            command = Command::new("sleep");
            command.arg("60");
        }
        command
    }

    /// Phần trả lời của `cloudflared`: chưa xong ở vài lần hỏi đầu.
    fn replies(host: &'static str) -> SocketAddr {
        let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let at = door.local_addr().unwrap();
        std::thread::spawn(move || {
            for (i, line) in door.incoming().enumerate() {
                let mut line = line.unwrap();
                let mut head = [0; 512];
                let n = line.read(&mut head).unwrap();
                let ready = head[..n].starts_with(b"GET /ready ");
                let (status, body) = match (ready, i < 4) {
                    (true, true) => ("503 Service Unavailable", r#"{"status":503}"#.to_owned()),
                    (true, false) => ("200 OK", r#"{"status":200}"#.to_owned()),
                    (false, true) => ("200 OK", r#"{"hostname":""}"#.to_owned()),
                    (false, false) => ("200 OK", format!(r#"{{"hostname":"{host}"}}"#)),
                };
                let _ = write!(line, "HTTP/1.0 {status}\r\nContent-Type: a/b\r\n\r\n{body}");
            }
        });
        at
    }

    fn alive(run: &mut Run) -> bool {
        matches!(run.child.try_wait(), Ok(None))
    }

    #[test]
    fn the_address_is_told_once_it_works() {
        let at = replies("mot-hai-ba.trycloudflare.com");
        let halt = Arc::new(AtomicBool::new(false));
        let (stop, (tx, rx)) = (halt.clone(), mpsc::channel());
        let work = std::thread::spawn(move || {
            let mut run = Run::spawn(idle(), at).unwrap();
            let asked = std::cell::Cell::new(0);
            // DNS chưa biết tên này ở lần hỏi đầu.
            let known = |_: &str| Some(asked.replace(asked.get() + 1) > 0);
            let end = run.watch(&stop, &known, &|step| tx.send(step).unwrap());
            (end, asked.get(), alive(&mut run))
        });
        let step = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(step, Step::Open("mot-hai-ba.trycloudflare.com".into()));
        halt.store(true, Relaxed);
        assert_eq!(work.join().unwrap(), (None, 2, true));
    }

    #[test]
    fn a_strange_address_is_not_used() {
        for host in ["evil.example.com", "a/b.trycloudflare.com", "A b.trycloudflare.com"] {
            let run = Run::spawn(idle(), replies(host)).unwrap();
            for _ in 0..4 {
                assert_eq!(run.host(), None);
            }
            assert!(run.ask("/quicktunnel").unwrap().contains(host));
            assert_eq!(run.host(), None);
        }
    }

    #[test]
    fn a_program_that_quits_says_why() {
        let (shell, flag) = if cfg!(windows) { ("cmd", "/c") } else { ("sh", "-c") };
        let cases = [
            ("failed to request quick Tunnel: Post: lookup: no such host", Snag::Offline),
            ("quick tunnel provisioning failed with status 429", Snag::Busy),
            ("Incorrect Usage: flag provided but not defined", Snag::Broken),
        ];
        for (text, snag) in cases {
            let mut command = Command::new(shell);
            command.args([flag, &format!("echo {text} 1>&2")]);
            let nobody = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
            let mut run = Run::spawn(command, nobody).unwrap();
            let tell = |step| panic!("{step:?}");
            assert_eq!(run.watch(&AtomicBool::new(false), &|_| None, &tell), Some(snag), "{text}");
        }
    }

    #[test]
    fn closing_it_stops_the_program() {
        let mut run = Run::spawn(idle(), SocketAddr::from((Ipv4Addr::LOCALHOST, 1))).unwrap();
        assert!(alive(&mut run));
        let id = run.child.id();
        drop(run);
        let left = if cfg!(windows) {
            let filter = format!("PID eq {id}");
            let out = Command::new("tasklist").args(["/NH", "/FI", &filter]).output().unwrap();
            String::from_utf8_lossy(&out.stdout).contains(&format!(" {id} "))
        } else {
            Path::new("/proc").join(id.to_string()).exists()
        };
        assert!(!left);
    }

    #[test]
    fn dns_answers_are_understood() {
        let head =
            |flags: [u8; 2], count| [&[7, 9], &flags[..], &[0, 1, 0, count, 0, 0, 0, 0]].concat();
        let ask = |flags, count| answered([7, 9], &head(flags, count));
        assert_eq!(ask([0x84, 0], 2), Some(true));
        assert_eq!(ask([0x84, 0], 0), Some(false));
        assert_eq!(ask([0x84, 3], 0), Some(false));
        // Máy khác trả lời thay, máy giữ tên đang hỏng, hoặc trả lời câu hỏi khác.
        assert_eq!(ask([0x80, 0], 2), None);
        assert_eq!(ask([0x84, 2], 0), None);
        assert_eq!(answered([7, 8], &head([0x84, 0], 2)), None);
        assert_eq!(answered([7, 9], &[7, 9, 0x84]), None);

        assert_eq!(agreed([Some(true), None].into_iter()), Some(true));
        assert_eq!(agreed([Some(true), Some(false)].into_iter()), Some(false));
        assert_eq!(agreed([None, None].into_iter()), None);

        let asked = question([7, 9], "ab.c");
        assert_eq!(asked[12..], [2, b'a', b'b', 1, b'c', 0, 0, 1, 0, 1]);

        let body = r#"{"Status":0,"Answer":[{"name":"a","type":2,"data":"x.ns.cloudflare.com."},{"data":"evil.example."}]}"#;
        assert_eq!(keeper_names(body), Some(vec!["x.ns.cloudflare.com".into()]));
        assert_eq!(keeper_names("<html>"), None);
    }
}
