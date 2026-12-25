//! Những việc phải làm trước khi xem được hạn mức của một công cụ, kèm lệnh để làm.

use super::cli::{Cli, Status};
use super::source::{self, Tool};
use crate::i18n::t;
use std::io;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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
                command: "irm https://chatgpt.com/codex/install.ps1 | iex",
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
        (Cli::Claude, false) => "irm https://claude.ai/install.ps1 | iex",
        (Cli::Claude, true) => "claude update",
        (Cli::Antigravity, false) => "irm https://antigravity.google/cli/install.ps1 | iex",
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

/// Mở một cửa sổ PowerShell chạy lệnh của bước đó, để người dùng theo dõi và trả lời nếu cần.
pub fn run(tool: Tool, step: &Step) -> io::Result<()> {
    let exe = Cli::of(tool).and_then(Cli::find);
    let script = script(step.command, exe.map(|p| p.to_string_lossy().into_owned()).as_deref());
    // Mở qua `start` để cửa sổ mới có đầu vào và đầu ra riêng, kể cả khi app chạy từ terminal.
    // Lệnh đi qua biến môi trường nên không phải thoát ký tự cho cmd.
    Command::new("cmd.exe")
        .raw_arg(r#"/c start "" powershell.exe -NoLogo -NoExit -Command iex $env:TOMOWIDGET_SETUP"#)
        .env("TOMOWIDGET_SETUP", script)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    recheck(tool);
    Ok(())
}

/// PATH của app có thể đã cũ so với lúc cài CLI, nên nạp lại, và gọi CLI bằng đường dẫn đầy đủ nếu
/// đã tìm thấy.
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
