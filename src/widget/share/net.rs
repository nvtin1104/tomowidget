//! Địa chỉ của máy này trong mạng, để máy khác tìm tới.

use std::net::Ipv4Addr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub ip: Ipv4Addr,
    /// Tên card mạng như hệ thống đặt: "Wi-Fi", "wlan0".
    pub name: String,
    pub wifi: bool,
}

/// Một card mạng đang nối.
#[derive(Clone, Debug)]
struct Card {
    address: Address,
    /// Có đường ra ngoài, tức là có bộ phát Wi-Fi hay router đứng sau.
    gateway: bool,
    /// Hệ thống ưu tiên số nhỏ hơn.
    metric: u32,
    /// Card do phần mềm tạo: máy ảo, Docker, VPN.
    software: bool,
}

/// Các địa chỉ máy khác có thể vào được, đứng đầu là địa chỉ dễ đúng nhất.
pub fn addresses() -> Vec<Address> {
    rank(cards())
}

fn rank(mut cards: Vec<Card>) -> Vec<Address> {
    // Mạng riêng của máy ảo không có đường ra, điện thoại không vào được từ đó.
    cards.retain(|c| (c.gateway || !c.software) && !c.address.ip.is_loopback());
    cards.sort_by_key(|c| (c.address.ip.is_link_local(), c.software, !c.gateway, c.metric));
    cards.into_iter().map(|c| c.address).collect()
}

#[cfg(windows)]
fn cards() -> Vec<Card> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, GetIfEntry2, IF_TYPE_IEEE80211,
        IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    let flags = GAA_FLAG_INCLUDE_GATEWAYS
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_DNS_SERVER
        | GAA_FLAG_SKIP_MULTICAST;
    let mut size = 16 << 10;
    // Kiểu u64 để vùng nhớ thẳng hàng với cấu trúc bên trong.
    let mut memory: Vec<u64> = Vec::new();
    let mut read = false;
    // Danh sách có thể dài ra giữa hai lần hỏi.
    for _ in 0..3 {
        memory.resize(size as usize / 8 + 1, 0);
        let first = memory.as_mut_ptr().cast();
        let error =
            unsafe { GetAdaptersAddresses(AF_INET.0.into(), flags, None, Some(first), &mut size) };
        if error == 0 {
            read = true;
            break;
        }
    }
    let mut cards = Vec::new();
    let mut next: *const IP_ADAPTER_ADDRESSES_LH = memory.as_ptr().cast();
    while read && let Some(card) = unsafe { next.as_ref() } {
        next = card.Next;
        if card.OperStatus != IfOperStatusUp {
            continue;
        }
        let mut row = MIB_IF_ROW2 { InterfaceLuid: card.Luid, ..Default::default() };
        // Bit đầu báo có phần cứng đứng sau.
        let hardware = unsafe { GetIfEntry2(&mut row) }.is_ok()
            && row.InterfaceAndOperStatusFlags._bitfield & 1 == 1;
        let name = unsafe { card.FriendlyName.to_string() }.unwrap_or_default();
        let mut unicast = card.FirstUnicastAddress;
        while let Some(one) = unsafe { unicast.as_ref() } {
            unicast = one.Next;
            // Đã hỏi riêng IPv4 nên mọi địa chỉ ở đây đều là kiểu này.
            let Some(at) = (unsafe { one.Address.lpSockaddr.cast::<SOCKADDR_IN>().as_ref() })
            else {
                continue;
            };
            let ip = Ipv4Addr::from(unsafe { at.sin_addr.S_un.S_addr }.to_ne_bytes());
            let wifi = card.IfType == IF_TYPE_IEEE80211;
            cards.push(Card {
                address: Address { ip, name: name.clone(), wifi },
                gateway: !card.FirstGatewayAddress.is_null(),
                metric: card.Ipv4Metric,
                software: !hardware,
            });
        }
    }
    cards
}

#[cfg(target_os = "linux")]
fn cards() -> Vec<Card> {
    let routes = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    let all = if_addrs::get_if_addrs().unwrap_or_default();
    all.into_iter()
        .filter_map(|card| {
            let std::net::IpAddr::V4(ip) = card.ip() else { return None };
            let device = std::path::Path::new("/sys/class/net").join(&card.name);
            let metric = way_out(&routes, &card.name);
            Some(Card {
                gateway: metric.is_some(),
                metric: metric.unwrap_or(u32::MAX),
                software: device
                    .canonicalize()
                    .is_ok_and(|path| path.starts_with("/sys/devices/virtual")),
                address: Address { ip, wifi: device.join("wireless").exists(), name: card.name },
            })
        })
        .collect()
}

/// Độ ưu tiên của đường ra ngoài qua card `name`, đọc từ `/proc/net/route`.
#[cfg(target_os = "linux")]
fn way_out(table: &str, name: &str) -> Option<u32> {
    let routes = table.lines().filter_map(|line| {
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        match fields[..] {
            [card, "00000000", _, _, _, _, metric, "00000000", ..] if card == name => {
                metric.parse().ok()
            }
            _ => None,
        }
    });
    routes.min()
}

/// Tên máy tính, để điện thoại hiện đang nối với máy nào.
pub fn host_name() -> String {
    let name = if cfg!(windows) {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    } else {
        std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default()
    };
    match name.trim() {
        "" => "TomoWidget".to_owned(),
        name => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str, ip: [u8; 4], gateway: bool, metric: u32, software: bool) -> Card {
        let address = Address { ip: ip.into(), name: name.into(), wifi: false };
        Card { address, gateway, metric, software }
    }

    fn names(cards: Vec<Card>) -> Vec<String> {
        rank(cards).into_iter().map(|a| a.name).collect()
    }

    #[test]
    fn the_real_network_comes_first() {
        assert_eq!(
            names(vec![
                card("vEthernet (WSL)", [172, 18, 160, 1], false, 5000, true),
                card("VPN", [10, 8, 0, 2], true, 5, true),
                card("Cáp nối thẳng", [169, 254, 3, 4], false, 1, false),
                card("Ethernet", [192, 168, 1, 9], true, 50, false),
                card("Wi-Fi", [192, 168, 88, 168], true, 30, false),
                card("Loopback", [127, 0, 0, 1], false, 75, false),
            ]),
            ["Wi-Fi", "Ethernet", "VPN", "Cáp nối thẳng"]
        );
        // Khi Hyper-V giữ card thật thì chỉ còn card ảo của nó có đường ra.
        assert_eq!(
            names(vec![card("vEthernet (LAN)", [192, 168, 1, 9], true, 25, true)]),
            ["vEthernet (LAN)"]
        );
    }

    #[test]
    fn reading_the_cards_of_this_machine_works() {
        for address in addresses() {
            assert!(!address.name.is_empty() && !address.ip.is_unspecified(), "{address:?}");
        }
        assert!(!host_name().is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_way_out_is_read_from_the_route_table() {
        let table = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\n\
                     wlan0\t00000000\t0158A8C0\t0003\t0\t0\t600\t00000000\t0\n\
                     eth0\t00000000\t0158A8C0\t0003\t0\t0\t100\t00000000\t0\n\
                     wlan0\t0058A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\n\
                     docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\n";
        assert_eq!(way_out(table, "wlan0"), Some(600));
        assert_eq!(way_out(table, "eth0"), Some(100));
        assert_eq!(way_out(table, "docker0"), None);
    }
}
