//! Phát Wi-Fi qua NetworkManager. Mạng được tạo ở dạng tạm và gắn với kết nối D-Bus này, nên app
//! tắt vì bất cứ lý do gì thì nó cũng tắt theo và không để lại gì trong danh sách mạng.

use super::{Air, PATIENCE, Snag, Step, TURN};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Instant;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const NAME: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
#[cfg(test)]
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const WIFI: u32 = 2;
/// Card này làm bộ phát được.
const CAN_SERVE: u32 = 0x40;
const DISCONNECTED: u32 = 30;
const ACTIVATED: u32 = 2;
const GONE: u32 = 4;

type Section<'a> = HashMap<&'a str, Value<'a>>;

pub fn run(air: &Air, halted: &dyn Fn() -> bool, tell: &dyn Fn(Step)) -> Result<(), Snag> {
    let bus = Connection::system().map_err(|e| snag(&e))?;
    let device = device(&bus)?;
    let (running, card) = start(&bus, air, &device).map_err(|e| {
        eprintln!("không phát được Wi-Fi: {e}");
        snag(&e)
    })?;
    let end = serve(&bus, &running, &card, halted, tell);
    let manager = Proxy::new(&bus, NAME, ROOT, NAME);
    let _ = manager.and_then(|m| m.call_method("DeactivateConnection", &(&running,)));
    end
}

fn snag(e: &zbus::Error) -> Snag {
    match e {
        zbus::Error::MethodError(name, ..) if name.ends_with(".PermissionDenied") => Snag::Denied,
        zbus::Error::MethodError(name, ..)
            if name.ends_with(".ServiceUnknown") || name.ends_with(".NameHasNoOwner") =>
        {
            Snag::Manager
        }
        zbus::Error::MethodError(..) => Snag::Broken,
        // Không có cả D-Bus của hệ thống.
        _ => Snag::Manager,
    }
}

/// Card Wi-Fi để phát. Ưu tiên card đang rảnh, vì phát thì phải ngừng vào mạng khác.
fn device(bus: &Connection) -> Result<OwnedObjectPath, Snag> {
    let all = Proxy::new(bus, NAME, ROOT, NAME)
        .and_then(|manager| manager.call::<_, _, Vec<OwnedObjectPath>>("GetDevices", &()))
        .map_err(|e| snag(&e))?;
    let able = all.into_iter().filter_map(|path| Some((radio(bus, &path)?, path)));
    able.min_by_key(|(busy, _)| *busy).map(|(_, path)| path).ok_or(Snag::Radio)
}

/// Card này đang bận hay rảnh. `None` là không phát Wi-Fi được.
fn radio(bus: &Connection, path: &OwnedObjectPath) -> Option<bool> {
    let device = Proxy::new(bus, NAME, path, "org.freedesktop.NetworkManager.Device").ok()?;
    if device.get_property::<u32>("DeviceType").ok()? != WIFI {
        return None;
    }
    let state = device.get_property::<u32>("State").ok()?;
    let face = "org.freedesktop.NetworkManager.Device.Wireless";
    let can = Proxy::new(bus, NAME, path, face).ok()?.get_property::<u32>("WirelessCapabilities");
    // Dưới mức này là card đang tắt hoặc chưa dùng được.
    (can.ok()? & CAN_SERVE != 0 && state >= DISCONNECTED).then_some(state != DISCONNECTED)
}

fn profile(air: &Air) -> HashMap<&'static str, Section<'_>> {
    HashMap::from([
        (
            "connection",
            HashMap::from([
                ("type", Value::from("802-11-wireless")),
                ("id", Value::from(air.name.as_str())),
                ("autoconnect", Value::from(false)),
            ]),
        ),
        (
            "802-11-wireless",
            HashMap::from([
                ("ssid", Value::from(air.name.as_bytes().to_vec())),
                ("mode", Value::from("ap")),
                // Băng tần này thì điện thoại nào cũng thấy.
                ("band", Value::from("bg")),
            ]),
        ),
        (
            "802-11-wireless-security",
            HashMap::from([
                ("key-mgmt", Value::from("wpa-psk")),
                ("psk", Value::from(air.password.as_str())),
                ("proto", Value::from(vec!["rsn"])),
                ("pairwise", Value::from(vec!["ccmp"])),
                ("group", Value::from(vec!["ccmp"])),
            ]),
        ),
        ("ipv4", HashMap::from([("method", Value::from("shared"))])),
        ("ipv6", HashMap::from([("method", Value::from("ignore"))])),
    ])
}

/// Trả về kết nối vừa bật và tên card mạng của nó.
fn start(
    bus: &Connection,
    air: &Air,
    device: &OwnedObjectPath,
) -> zbus::Result<(OwnedObjectPath, String)> {
    let manager = Proxy::new(bus, NAME, ROOT, NAME)?;
    let options = HashMap::from([
        ("persist", Value::from("volatile")),
        ("bind-activation", Value::from("dbus-client")),
    ]);
    let none = OwnedObjectPath::try_from("/").map_err(zbus::Error::from)?;
    let (_, running, _): (OwnedObjectPath, OwnedObjectPath, HashMap<String, OwnedValue>) =
        manager.call("AddAndActivateConnection2", &(profile(air), device, none, options))?;
    let card = Proxy::new(bus, NAME, device, "org.freedesktop.NetworkManager.Device")?;
    Ok((running, card.get_property("Interface")?))
}

fn serve(
    bus: &Connection,
    running: &OwnedObjectPath,
    card: &str,
    halted: &dyn Fn() -> bool,
    tell: &dyn Fn(Step),
) -> Result<(), Snag> {
    let face = "org.freedesktop.NetworkManager.Connection.Active";
    let running = zbus::blocking::proxy::Builder::<Proxy<'_>>::new(bus)
        .destination(NAME)
        .and_then(|b| b.path(running))
        .and_then(|b| b.interface(face))
        // Kết nối biến mất thì phải thấy ngay, chứ không phải giá trị cũ.
        .and_then(|b| b.cache_properties(zbus::proxy::CacheProperties::No).build())
        .map_err(|e| snag(&e))?;
    let began = Instant::now();
    let mut open = false;
    let mut inside = 0;
    while !halted() {
        match running.get_property::<u32>("State") {
            Ok(ACTIVATED) if !open => {
                open = true;
                tell(Step::Open(own(card)));
            }
            Ok(ACTIVATED) => {
                let own = own(card);
                let table = std::fs::read_to_string("/proc/net/arp").unwrap_or_default();
                let now = own.map_or(0, |own| guests(&table, card, own));
                if now != inside {
                    inside = now;
                    tell(Step::Inside(now, own));
                }
            }
            Ok(state) if state < GONE && !open && began.elapsed() < PATIENCE => {}
            _ => return Err(Snag::Broken),
        }
        std::thread::sleep(TURN);
    }
    Ok(())
}

fn own(card: &str) -> Option<Ipv4Addr> {
    let all = if_addrs::get_if_addrs().ok()?;
    all.into_iter().filter(|one| one.name == card).find_map(|one| match one.ip() {
        IpAddr::V4(ip) => Some(ip),
        IpAddr::V6(_) => None,
    })
}

/// Số máy hệ thống đang biết địa chỉ phần cứng trong mạng của card này.
fn guests(table: &str, card: &str, own: Ipv4Addr) -> usize {
    let near = |ip: &str| {
        ip.parse::<Ipv4Addr>().is_ok_and(|ip| ip.octets()[..3] == own.octets()[..3] && ip != own)
    };
    let known = |line: &&str| {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        matches!(fields[..], [ip, _, flags, _, _, on] if on == card && flags != "0x0" && near(ip))
    };
    table.lines().filter(known).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cần NetworkManager đang chạy. Chỉ nhờ nó xét cấu hình rồi xóa ngay, không phát gì.
    #[test]
    #[ignore = "dùng NetworkManager thật của máy"]
    fn real_manager() {
        let bus = Connection::system().unwrap();
        let settings =
            Proxy::new(&bus, NAME, "/org/freedesktop/NetworkManager/Settings", SETTINGS).unwrap();
        let try_add = |air: &Air| -> zbus::Result<OwnedObjectPath> {
            settings.call("AddConnectionUnsaved", &(profile(air),))
        };
        let path = try_add(&Air::new()).unwrap();
        let one = Proxy::new(&bus, NAME, &path, format!("{SETTINGS}.Connection")).unwrap();
        let kept: HashMap<String, HashMap<String, OwnedValue>> =
            one.call("GetSettings", &()).unwrap();
        one.call_method("Delete", &()).unwrap();
        let kept =
            |section: &str, name: &str| <&str>::try_from(&kept[section][name]).unwrap().to_owned();
        assert_eq!(kept("802-11-wireless", "mode"), "ap");
        assert_eq!(kept("802-11-wireless-security", "key-mgmt"), "wpa-psk");
        assert_eq!(kept("ipv4", "method"), "shared");
        // Mật khẩu ngắn quá thì nó phải chê, tức là nó có xét thật.
        let short = Air { password: "short".into(), ..Air::new() };
        assert!(try_add(&short).unwrap_err().to_string().contains("psk"));
        // Hai tùy chọn lúc bật phải đúng, nên chỉ được chê ở card mạng.
        let root = OwnedObjectPath::try_from("/").unwrap();
        println!("{}", start(&bus, &Air::new(), &root).unwrap_err());
    }

    #[test]
    fn only_phones_on_this_network_are_counted() {
        let table = "IP address       HW type     Flags       HW address            Mask     Device\n\
                     10.42.0.17       0x1         0x2         aa:bb:cc:dd:ee:01     *        wlan0\n\
                     10.42.0.23       0x1         0x0         00:00:00:00:00:00     *        wlan0\n\
                     192.168.1.1      0x1         0x2         aa:bb:cc:dd:ee:02     *        wlan0\n\
                     10.42.0.40       0x1         0x2         aa:bb:cc:dd:ee:03     *        eth0\n";
        assert_eq!(guests(table, "wlan0", [10, 42, 0, 1].into()), 1);
        assert_eq!(guests("", "wlan0", [10, 42, 0, 1].into()), 0);
    }
}
