//! Tường lửa Windows có cho máy khác vào không, và cách xin mở.
//!
//! Đọc thì ai cũng đọc được. Đổi thì phải có quyền quản trị, nên app tự chạy thêm một bản của
//! chính nó với [`ALLOW_ARG`]; Windows hỏi người dùng trước khi cho chạy.

use eframe::egui::Context;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Tham số của bản chạy bằng quyền quản trị: chỉ thêm luật tường lửa rồi thoát.
#[cfg(windows)]
pub const ALLOW_ARG: &str = "--allow-firewall";
const AGAIN: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(windows), expect(dead_code, reason = "chỉ Windows đọc được tường lửa"))]
pub enum Wall {
    /// Chưa đọc được, hoặc hệ điều hành này không cho đọc.
    #[default]
    Unknown,
    Open,
    /// Chưa có luật nào cho app. Thường thì Windows sẽ hỏi khi cổng mở lần đầu.
    Unset,
    Blocked,
}

/// Hai việc cần cho qua: máy khác vào cổng, và nghe lời chào của máy tính khác.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Walls {
    pub enter: Wall,
    pub hear: Wall,
}

#[derive(Default)]
struct Seen {
    walls: Walls,
    at: Option<Instant>,
    reading: bool,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    walls: Walls { enter: Wall::Unknown, hear: Wall::Unknown },
    at: None,
    reading: false,
});

/// Trạng thái mới nhất. Đọc lại ở luồng riêng vì danh sách luật dài hàng trăm dòng.
pub fn look(ctx: &Context) -> Walls {
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if !cfg!(test) && !seen.reading && seen.at.is_none_or(|at| at.elapsed() > AGAIN) {
        seen.reading = true;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let walls = system::read();
            let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
            let changed = seen.walls != walls;
            *seen = Seen { walls, at: Some(Instant::now()), reading: false };
            drop(seen);
            if changed {
                ctx.request_repaint();
            }
        });
    }
    seen.walls
}

#[cfg(windows)]
pub use system::{allow, ask};

#[cfg(not(windows))]
mod system {
    /// Mỗi bản Linux dùng một tường lửa khác nhau, và đọc luật cần quyền quản trị.
    pub fn read() -> super::Walls {
        super::Walls::default()
    }
}

#[cfg(windows)]
mod system {
    use super::{ALLOW_ARG, Wall, Walls};
    use std::path::Path;
    use windows::Win32::NetworkManagement::WindowsFirewall::{
        INetFwPolicy2, INetFwRule, NET_FW_ACTION_ALLOW, NET_FW_IP_PROTOCOL_ANY,
        NET_FW_IP_PROTOCOL_TCP, NET_FW_IP_PROTOCOL_UDP, NET_FW_PROFILE_TYPE2, NET_FW_PROFILE2_ALL,
        NET_FW_RULE_DIR_IN, NetFwPolicy2, NetFwRule,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, IDispatch,
    };
    use windows::Win32::System::Ole::IEnumVARIANT;
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::{BSTR, HSTRING, Interface, Result, w};

    const NAME: &str = "TomoWidget";
    /// Miền, riêng tư, công cộng.
    const PROFILES: [i32; 3] = [1, 2, 4];

    /// Một luật đang có hiệu lực cho việc vào app này.
    #[derive(Clone, Copy)]
    pub(super) struct Rule {
        pub allow: bool,
        pub profiles: i32,
        pub protocol: i32,
    }

    impl Rule {
        fn covers(&self, protocol: i32) -> bool {
            [protocol, NET_FW_IP_PROTOCOL_ANY.0].contains(&self.protocol)
        }
    }

    /// `walls` là các loại mạng đang dùng mà tường lửa đang bật, dạng cờ bit.
    pub(super) fn judge(rules: &[Rule], walls: i32) -> Wall {
        let on = PROFILES.into_iter().filter(|p| walls & p != 0);
        let each = on.map(|profile| {
            let mut here = rules.iter().filter(|r| r.profiles & profile != 0).peekable();
            // Có cả hai loại luật thì luật chặn thắng.
            match (here.peek().is_some(), here.all(|r| r.allow)) {
                (false, _) => Wall::Unset,
                (true, true) => Wall::Open,
                (true, false) => Wall::Blocked,
            }
        });
        let each: Vec<_> = each.collect();
        let worst = [Wall::Blocked, Wall::Unset].into_iter().find(|w| each.contains(w));
        worst.unwrap_or(Wall::Open)
    }

    /// Chạy `f` với COM đã bật ở luồng này.
    fn with_com<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
        // SAFETY: mỗi lần bật thành công có đúng một lần tắt, sau khi mọi đối tượng đã được bỏ.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let out = f();
            CoUninitialize();
            out
        }
    }

    fn policy() -> Result<INetFwPolicy2> {
        // SAFETY: COM đã bật nhờ `with_com`.
        unsafe { CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER) }
    }

    fn text(from: &BSTR) -> String {
        String::from_utf16_lossy(from)
    }

    /// Các luật đang bật cho việc vào chương trình `exe`, bằng TCP hoặc UDP.
    fn rules(policy: &INetFwPolicy2, exe: &Path) -> Result<Vec<INetFwRule>> {
        let exe = exe.to_string_lossy().to_lowercase();
        // SAFETY: mỗi phần tử lấy ra được VARIANT tự giải phóng.
        unsafe {
            let all: IEnumVARIANT = policy.Rules()?._NewEnum()?.cast()?;
            let mut out = Vec::new();
            loop {
                let (mut one, mut count) = ([VARIANT::default()], 0);
                all.Next(&mut one, &mut count).ok()?;
                if count == 0 {
                    return Ok(out);
                }
                let rule: INetFwRule = IDispatch::try_from(&one[0])?.cast()?;
                let ours = [NET_FW_IP_PROTOCOL_TCP, NET_FW_IP_PROTOCOL_UDP, NET_FW_IP_PROTOCOL_ANY];
                if rule.ApplicationName().is_ok_and(|a| text(&a).to_lowercase() == exe)
                    && rule.Direction()? == NET_FW_RULE_DIR_IN
                    && rule.Enabled()?.as_bool()
                    && ours.map(|kind| kind.0).contains(&rule.Protocol()?)
                {
                    out.push(rule);
                }
            }
        }
    }

    pub fn read() -> Walls {
        with_com(|| {
            let policy = policy()?;
            let exe = std::env::current_exe()?;
            // SAFETY: chỉ đọc.
            unsafe {
                let now = policy.CurrentProfileTypes()?;
                let mut walls = 0;
                for profile in PROFILES.into_iter().filter(|p| now & p != 0) {
                    let kind = NET_FW_PROFILE_TYPE2(profile);
                    if policy.get_FirewallEnabled(kind)?.as_bool() {
                        walls |= profile;
                    }
                }
                let list: Result<Vec<_>> = rules(&policy, &exe)?
                    .iter()
                    .map(|rule| {
                        let allow = rule.Action()? == NET_FW_ACTION_ALLOW;
                        Ok(Rule { allow, profiles: rule.Profiles()?, protocol: rule.Protocol()? })
                    })
                    .collect();
                let list = list?;
                let judge = |protocol: i32| {
                    let rules: Vec<_> =
                        list.iter().filter(|r| r.covers(protocol)).copied().collect();
                    judge(&rules, walls)
                };
                Ok(Walls {
                    enter: judge(NET_FW_IP_PROTOCOL_TCP.0),
                    hear: judge(NET_FW_IP_PROTOCOL_UDP.0),
                })
            }
        })
        .inspect_err(|e| eprintln!("không đọc được tường lửa: {e}"))
        .unwrap_or_default()
    }

    /// Xin Windows chạy bản có quyền quản trị. Người dùng thấy hộp thoại xác nhận của hệ thống.
    pub fn ask() {
        std::thread::spawn(|| {
            let Ok(exe) = std::env::current_exe() else { return };
            let (exe, arg) = (HSTRING::from(exe.as_path()), HSTRING::from(ALLOW_ARG));
            // SAFETY: các chuỗi sống qua lời gọi. Bị từ chối thì hàm chỉ trả mã lỗi.
            unsafe { ShellExecuteW(None, w!("runas"), &exe, &arg, None, SW_HIDE) };
        });
    }

    /// Phần chạy bằng quyền quản trị: cho các máy trong cùng mạng vào app này, và tắt những luật
    /// đang chặn nó. Không đụng tới luật của chương trình khác.
    pub fn allow() -> Result<()> {
        with_com(|| {
            let policy = policy()?;
            let exe = std::env::current_exe()?;
            // SAFETY: các đối tượng COM được giữ tới hết lời gọi.
            unsafe {
                for rule in rules(&policy, &exe)? {
                    let ours = text(&rule.Name()?) == NAME;
                    if ours || rule.Action()? != NET_FW_ACTION_ALLOW {
                        rule.SetEnabled(false.into())?;
                    }
                }
                let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
                rule.SetName(&BSTR::from(NAME))?;
                rule.SetDescription(&BSTR::from("File sharing on the local network"))?;
                rule.SetApplicationName(&BSTR::from(exe.to_string_lossy().as_ref()))?;
                // TCP để chuyển file, UDP để các máy tính tìm thấy nhau.
                rule.SetProtocol(NET_FW_IP_PROTOCOL_ANY.0)?;
                rule.SetRemoteAddresses(&BSTR::from("LocalSubnet"))?;
                rule.SetDirection(NET_FW_RULE_DIR_IN)?;
                rule.SetProfiles(NET_FW_PROFILE2_ALL.0)?;
                rule.SetAction(NET_FW_ACTION_ALLOW)?;
                rule.SetEnabled(true.into())?;
                policy.Rules()?.Add(&rule)
            }
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_blocking_rule_wins_and_every_network_counts() {
            let tcp = NET_FW_IP_PROTOCOL_TCP.0;
            let rule = |allow, profiles| Rule { allow, profiles, protocol: tcp };
            assert!(rule(true, 1).covers(tcp) && !rule(true, 1).covers(NET_FW_IP_PROTOCOL_UDP.0));
            let any = Rule { protocol: NET_FW_IP_PROTOCOL_ANY.0, ..rule(true, 1) };
            assert!(any.covers(tcp) && any.covers(NET_FW_IP_PROTOCOL_UDP.0));
            assert_eq!(judge(&[], 4), Wall::Unset);
            assert_eq!(judge(&[rule(true, 4)], 4), Wall::Open);
            // Luật chỉ cho mạng riêng tư thì mạng công cộng vẫn chưa thông.
            assert_eq!(judge(&[rule(true, 2)], 4), Wall::Unset);
            assert_eq!(judge(&[rule(true, 2)], 2 | 4), Wall::Unset);
            assert_eq!(judge(&[rule(true, i32::MAX), rule(false, 4)], 4), Wall::Blocked);
            assert_eq!(judge(&[rule(true, i32::MAX), rule(false, 4)], 2), Wall::Open);
            // Tường lửa đang tắt.
            assert_eq!(judge(&[rule(false, 4)], 0), Wall::Open);
        }

        #[test]
        fn reading_needs_no_special_rights() {
            assert!(read().enter != Wall::Unknown && read().hear != Wall::Unknown);
        }
    }
}
