//! Những việc phải làm trước khi xem được hạn mức của một công cụ, kèm lệnh để làm.

use super::cli::{Cli, Status};
use super::source::{self, Tool};
use crate::i18n::t;
use std::io;
use std::process::Command;

/// Lệnh cài chính thức của Codex, Claude Code và Antigravity.
#[cfg(windows)]
pub const INSTALL: [&str; 3] = [
    "irm https://chatgpt.com/codex/install.ps1 | iex",
    "irm https://claude.ai/install.ps1 | iex",
    "irm https://antigravity.google/cli/install.ps1 | iex",
];
#[cfg(not(windows))]
pub const INSTALL: [&str; 3] = [
    "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
    "curl -fsSL https://claude.ai/install.sh | bash",
    "curl -fsSL https://antigravity.google/cli/install.sh | bash",
];

pub struct Step {
    pub title: &'static str,
    /// Lệnh hiện cho người dùng xem và sao chép.
    pub command: &'static str,
    pub done: bool,
}

/// Đã đủ điều kiện để xem hạn mức. Lúc còn đang hỏi thì coi như đủ, để widget không chớp tắt mỗi
/// lần mở app; riêng khi đang thiết lập thì chờ CLI trả lời đã.
pub fn ready(tool: Tool) -> bool {
    match Cli::of(tool) {
        Some(cli) => {
            cli.installed()
                && match cli.usage().status {
                    Status::NoPlan | Status::Outdated => false,
                    Status::Loading => !cli.in_setup(),
                    Status::Ready | Status::Failed => true,
                }
        }
        None => {
            let data = source::snapshot(tool);
            match data.status {
                source::Status::Missing => false,
                source::Status::Ready => !data.limits.is_empty(),
                source::Status::Loading | source::Status::Broken => true,
            }
        }
    }
}

pub fn steps(tool: Tool) -> [Step; 2] {
    let Some(cli) = Cli::of(tool) else {
        let data = source::snapshot(tool);
        return [
            Step {
                title: t("Cài Codex"),
                command: INSTALL[0],
                done: data.status != source::Status::Missing,
            },
            Step {
                title: t("Đăng nhập rồi gửi một tin nhắn"),
                command: "codex",
                done: !data.limits.is_empty(),
            },
        ];
    };
    let status = cli.usage().status;
    let old = status == Status::Outdated;
    let install = match (cli, old) {
        (Cli::Claude, false) => INSTALL[1],
        (Cli::Claude, true) => "claude update",
        (Cli::Antigravity, false) => INSTALL[2],
        (Cli::Antigravity, true) => "agy update",
    };
    [
        Step {
            title: match (old, cli) {
                (true, _) => t("Cập nhật CLI"),
                (false, Cli::Claude) => t("Cài Claude Code CLI"),
                (false, Cli::Antigravity) => t("Cài Antigravity CLI"),
            },
            command: install,
            done: cli.installed() && !old,
        },
        Step {
            title: t("Đăng nhập tài khoản"),
            command: match cli {
                Cli::Claude => "claude auth login",
                Cli::Antigravity => "agy",
            },
            done: cli.installed() && matches!(status, Status::Ready | Status::Failed),
        },
    ]
}

/// Mở một cửa sổ lệnh chạy lệnh của bước đó, để người dùng theo dõi và trả lời nếu cần.
pub fn run(tool: Tool, step: &Step) -> io::Result<()> {
    let exe = Cli::of(tool).and_then(Cli::find);
    let script = script(step.command, exe.map(|p| p.to_string_lossy().into_owned()).as_deref());
    open(script)?;
    recheck(tool);
    Ok(())
}

/// Như [`run`], cho một lệnh cài của phần khác trong app.
pub fn launch(command: &str) -> io::Result<()> {
    open(script(command, None))
}

#[cfg(windows)]
fn open(script: String) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Mở qua `start` để cửa sổ mới có đầu vào và đầu ra riêng, kể cả khi app chạy từ terminal.
    // Lệnh đi qua biến môi trường nên không phải thoát ký tự cho cmd.
    Command::new("cmd.exe")
        .raw_arg(r#"/c start "" powershell.exe -NoLogo -NoExit -Command iex $env:TOMOWIDGET_SETUP"#)
        .env("TOMOWIDGET_SETUP", script)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(drop)
}

/// Không có cách chung để mở terminal, nên thử lần lượt. Lệnh đi qua tham số chứ không qua biến
/// môi trường, vì có terminal chỉ nhờ một tiến trình có sẵn mở thêm cửa sổ.
#[cfg(not(windows))]
fn open(script: String) -> io::Result<()> {
    const TERMINALS: [(&str, &[&str]); 16] = [
        ("xdg-terminal-exec", &[]),
        ("x-terminal-emulator", &["-e"]),
        ("ptyxis", &["--"]),
        ("gnome-terminal", &["--"]),
        ("kgx", &["--"]),
        ("konsole", &["-e"]),
        ("xfce4-terminal", &["-x"]),
        ("mate-terminal", &["-x"]),
        ("cosmic-term", &["--"]),
        ("ghostty", &["-e"]),
        ("kitty", &[]),
        ("alacritty", &["-e"]),
        ("foot", &[]),
        ("wezterm", &["start", "--"]),
        ("urxvt", &["-e"]),
        ("xterm", &["-e"]),
    ];
    for (name, args) in TERMINALS {
        match Command::new(name).args(args).args(["bash", "-c", &script]).spawn() {
            Ok(mut child) => {
                // Đợi ở luồng khác để tiến trình đã đóng không nằm lại.
                std::thread::spawn(move || child.wait());
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, "không tìm thấy terminal nào"))
}

/// Gọi CLI bằng đường dẫn đầy đủ nếu đã tìm thấy, và giữ cửa sổ mở sau khi lệnh xong.
#[cfg(not(windows))]
fn script(command: &str, exe: Option<&str>) -> String {
    let quote = |text: &str| format!("'{}'", text.replace('\'', r"'\''"));
    let command = match (command.split_once(' ').unwrap_or((command, "")), exe) {
        (("claude" | "agy", rest), Some(exe)) => format!("{} {rest}", quote(exe)),
        // `pipefail` để tải hỏng cũng tính là lỗi.
        (("curl", _), _) => format!(
            "echo {}; if bash -o pipefail -c {}; then echo {}; else echo {}; fi",
            quote(t("Đang tải và cài, có thể mất vài phút. Đừng đóng cửa sổ này.")),
            quote(command),
            quote(t("Đã cài xong. Bạn có thể đóng cửa sổ này và quay lại TomoWidget.")),
            quote(t("Chưa cài được. Xem lỗi ở trên rồi bấm Chạy lại trong TomoWidget.")),
        ),
        _ => command.to_owned(),
    };
    format!("export PATH=\"$HOME/.local/bin:$PATH\"; {}; exec bash", command.trim_end())
}

/// PATH của app có thể đã cũ so với lúc cài CLI, nên nạp lại, và gọi CLI bằng đường dẫn đầy đủ nếu
/// đã tìm thấy.
#[cfg(windows)]
fn script(command: &str, exe: Option<&str>) -> String {
    let quote = |text: &str| format!("'{}'", text.replace('\'', "''"));
    let command = match (command.split_once(' ').unwrap_or((command, "")), exe) {
        (("claude" | "agy", rest), Some(exe)) => format!("& {} {rest}", quote(exe)),
        // Bộ cài tải im lặng vài phút, và khi lỗi thì gọi `exit`, đóng luôn cửa sổ. Chạy nó trong
        // tiến trình con rồi báo kết quả.
        (("irm", _), _) => format!(
            "Write-Host {}; powershell.exe -NoProfile -Command {}; \
             if ($LASTEXITCODE -eq 0) {{ Write-Host {} -ForegroundColor Green }} \
             else {{ Write-Host {} -ForegroundColor Red }}",
            quote(t("Đang tải và cài, có thể mất vài phút. Đừng đóng cửa sổ này.")),
            quote(command),
            quote(t("Đã cài xong. Bạn có thể đóng cửa sổ này và quay lại TomoWidget.")),
            quote(t("Chưa cài được. Xem lỗi ở trên rồi bấm Chạy lại trong TomoWidget.")),
        ),
        _ => command.to_owned(),
    };
    format!(
        "$env:Path = [Environment]::GetEnvironmentVariable('Path','Machine') + ';' + \
         [Environment]::GetEnvironmentVariable('Path','User'); {}",
        command.trim_end()
    )
}

/// Hỏi lại ngay, và hỏi dày hơn trong ít phút tới.
pub fn recheck(tool: Tool) {
    if let Some(cli) = Cli::of(tool) {
        cli.recheck();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chạy thật bằng bash, thay `exec bash` ở cuối để không chờ người dùng gõ.
    #[cfg(not(windows))]
    #[test]
    fn commands_run_in_bash() {
        let run = |command, exe| {
            let script = script(command, exe);
            let script = script.strip_suffix("; exec bash").unwrap();
            let out = Command::new("bash").args(["-c", script]).output().unwrap();
            String::from_utf8(out.stdout).unwrap()
        };
        assert_eq!(run("claude auth login", Some("/bin/echo")), "auth login\n");
        assert!(script("agy", Some("/a'b/agy")).contains(r"'/a'\''b/agy'"));
        assert!(script("agy", None).contains("; agy; exec bash"));
        // Tải hỏng thì phải báo hỏng, dù phần sau dấu | vẫn chạy được.
        let out = run("curl -fsS file:///khong/co | sh", None);
        assert!(
            out.contains(t("Chưa cài được. Xem lỗi ở trên rồi bấm Chạy lại trong TomoWidget."))
        );
    }

    #[cfg(windows)]
    #[test]
    fn commands_use_the_cli_that_was_found() {
        let run = |command, exe| script(command, exe).split_once("; ").unwrap().1.to_owned();
        assert_eq!(
            run("claude auth login", Some(r"C:\a'b\claude.exe")),
            r"& 'C:\a''b\claude.exe' auth login"
        );
        assert_eq!(run("agy", Some(r"C:\agy.exe")), r"& 'C:\agy.exe'");
        assert_eq!(run("agy", None), "agy");
        let install = "irm https://claude.ai/install.ps1 | iex";
        assert!(run(install, Some("x")).contains(&format!("-Command '{install}'")));
    }

    #[test]
    fn nothing_is_ready_without_its_cli() {
        for tool in [Tool::Claude, Tool::Antigravity] {
            assert!(!ready(tool));
            assert!(steps(tool).iter().all(|s| !s.done));
        }
    }
}
