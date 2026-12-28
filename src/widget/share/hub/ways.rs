//! Các đường để máy khác vào: cùng mạng, qua đường hầm của Cloudflare, hoặc qua Wi-Fi do chính máy
//! này phát. Hai đường sau chỉ mở khi người dùng bấm, và đóng theo cổng chia sẻ.

use super::super::hotspot::{self, Air, Hotspot};
use super::super::tunnel::{self, Tunnel};
use super::{Code, Door, Hub, Link, State};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Không ai dùng trong chừng này thì đường hầm hay Wi-Fi tự đóng.
const UNUSED: Duration = Duration::from_secs(30 * 60);
/// Đang chờ cài `cloudflared` thì tìm lại nó sau mỗi quãng này.
const LOOK: Duration = Duration::from_secs(2);
/// Windows luôn cho máy phát Wi-Fi địa chỉ này. Dùng khi chưa hỏi được.
const USUAL: Ipv4Addr = Ipv4Addr::new(192, 168, 137, 1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Way {
    /// Cùng mạng với máy này.
    #[default]
    Near,
    /// Từ mạng khác, qua đường hầm.
    Far,
    /// Vào Wi-Fi do máy này phát.
    Own,
}

impl Way {
    pub const ALL: [Self; 3] = [Self::Near, Self::Far, Self::Own];

    /// Mã trong QR dùng được trong bao lâu. Liên kết qua Internet thường được gửi cho người khác
    /// bằng tin nhắn, nên cho họ thêm thời gian.
    pub fn code_time(self) -> Duration {
        Duration::from_secs(if self == Self::Far { 600 } else { 180 })
    }
}

/// Vì sao không mở được.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Snag {
    /// Không ra được Internet.
    Offline,
    /// Cloudflare tạm không cho mở thêm.
    Busy,
    /// Không có card Wi-Fi phát được, hoặc Wi-Fi đang tắt.
    Radio,
    /// Card Wi-Fi đang bận việc khác.
    #[cfg(windows)]
    InUse,
    /// Không chạy NetworkManager.
    #[cfg(not(windows))]
    Manager,
    /// Hệ thống không cho phép.
    Denied,
    Broken,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Gate {
    #[default]
    Shut,
    Opening,
    Open,
    Failed(Snag),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ways {
    /// Đường đang hiện trên thẻ liên kết.
    pub now: Way,
    pub far: Gate,
    /// Tên miền của đường hầm khi nó đang mở.
    pub host: Option<String>,
    /// Đã cài `cloudflared`. `None` là chưa xem.
    pub tool: Option<bool>,
    pub own: Gate,
    /// Mạng Wi-Fi đang phát.
    pub air: Option<Air>,
    /// Số máy đang ở trong mạng đó.
    pub inside: usize,
    /// Thẻ đang ở bước mở trang web, sau bước vào Wi-Fi.
    pub second: bool,
    address: Option<Ipv4Addr>,
    /// Lần cuối giao diện cần biết đã cài `cloudflared` chưa.
    looking: Option<Instant>,
    /// Lượt mở của từng đường. Tin của lượt cũ đến muộn thì bỏ.
    turns: [u64; 2],
    used: [Option<Instant>; 2],
}

impl Ways {
    pub fn gate(&self, way: Way) -> Gate {
        match way {
            Way::Near => Gate::Open,
            Way::Far => self.far,
            Way::Own => self.own,
        }
    }

    /// Địa chỉ của máy này trong mạng Wi-Fi nó phát.
    pub fn own_address(&self) -> Option<Ipv4Addr> {
        let usual = cfg!(windows).then_some(USUAL);
        self.address.or(usual)
    }

    fn gate_mut(&mut self, way: Way) -> &mut Gate {
        if way == Way::Far { &mut self.far } else { &mut self.own }
    }

    /// Lượt mở đang được muốn.
    fn wanted(&self, way: Way) -> Option<u64> {
        matches!(self.gate(way), Gate::Opening | Gate::Open).then(|| self.turns[slot(way)])
    }
}

fn slot(way: Way) -> usize {
    usize::from(way == Way::Own)
}

/// Thẻ liên kết đang hiện gì.
#[derive(Clone, Debug, PartialEq)]
pub enum Card {
    Code(Arc<Link>),
    /// Chưa có mã QR: cần bấm mở, đang mở, hoặc không mở được.
    Shut,
}

impl State {
    pub(super) fn card(&self) -> Option<Card> {
        let open = self.code.is_some() && matches!(self.door, Door::Open(_));
        open.then(|| self.link.clone().map_or(Card::Shut, Card::Code))
    }

    /// Nội dung mã QR của đường đang chọn. `None` là đường đó chưa thông.
    pub(super) fn url(&self, port: u16, code: &str) -> Option<String> {
        let ways = &self.ways;
        let page = |ip: Ipv4Addr| format!("http://{ip}:{port}/#c={code}");
        match ways.now {
            Way::Near => self.addresses.get(self.chosen_index()).map(|at| page(at.ip)),
            Way::Far => ways.host.as_ref().map(|host| format!("https://{host}/#c={code}")),
            Way::Own if ways.own != Gate::Open => None,
            Way::Own if ways.second => ways.own_address().map(page),
            Way::Own => ways.air.as_ref().map(Air::code),
        }
    }

    /// Thẻ sang nội dung khác thì đếm giờ lại từ đầu, với mã mới.
    fn turn_card(&mut self) {
        if self.code.is_some() {
            self.code = Some(Code::new(self.ways.now));
        }
        self.draw_link();
    }

    /// Đóng một đường, hoặc ghi nhận là nó đã hỏng.
    fn shut_way(&mut self, way: Way, gate: Gate) {
        let was = std::mem::replace(self.ways.gate_mut(way), gate);
        if way == Way::Far {
            self.ways.host = None;
            // Lần sau tên miền khác, nên những máy này không còn đường về.
            while let Some(id) = self.devices.iter().find(|d| d.far).map(|d| d.id) {
                self.unlink(id);
            }
        } else {
            (self.ways.air, self.ways.address) = (None, None);
            (self.ways.inside, self.ways.second) = (0, false);
        }
        if was != gate && self.ways.now == way {
            self.turn_card();
        }
    }

    pub(super) fn shut_ways(&mut self) {
        self.shut_way(Way::Far, Gate::Shut);
        self.shut_way(Way::Own, Gate::Shut);
        self.ways.now = Way::Near;
    }

    fn use_way(&mut self, way: Way) {
        self.ways.used[slot(way)] = Some(Instant::now());
    }

    /// Đóng những đường không ai dùng nữa.
    fn shut_unused(&mut self, now: Instant) {
        for way in [Way::Far, Way::Own] {
            let used = self.ways.used[slot(way)];
            let idle = used.is_none_or(|at| now.saturating_duration_since(at) > UNUSED);
            if idle && self.ways.gate(way) == Gate::Open {
                self.version += 1;
                self.shut_way(way, Gate::Shut);
            }
        }
    }
}

impl Hub {
    // ------------------------------------------------------------ cho giao diện

    /// Chọn đường để liên kết, và mở thẻ nếu nó đang đóng.
    pub fn choose_way(&self, way: Way) {
        self.change(|state| {
            state.ways.now = way;
            state.code = Some(Code::new(way));
            state.draw_link();
        });
    }

    /// Bắt đầu mở đường hầm hoặc phát Wi-Fi.
    pub fn open_way(&self, way: Way) {
        self.change(|state| {
            if way == Way::Near || state.ways.wanted(way).is_some() {
                return;
            }
            *state.ways.gate_mut(way) = Gate::Opening;
            state.ways.turns[slot(way)] += 1;
            state.use_way(way);
            if way == Way::Own {
                state.ways.air = Some(Air::new());
            }
        });
    }

    pub fn close_way(&self, way: Way) {
        if way != Way::Near {
            self.change(|state| state.shut_way(way, Gate::Shut));
        }
    }

    /// Đổi giữa mã để vào Wi-Fi và mã để mở trang, khi app không tự biết điện thoại đã vào.
    pub fn second_step(&self, second: bool) {
        self.change(|state| {
            state.ways.second = second;
            state.turn_card();
        });
    }

    /// Giao diện đang nói về `cloudflared`, nên cài xong là phải thấy ngay.
    pub fn look_for_tool(&self) {
        self.lock().ways.looking = Some(Instant::now());
    }

    // ------------------------------------------------------------ cho máy chủ

    /// Đây là tên miền của đường hầm đang mở.
    pub fn is_tunnel(&self, host: &str) -> bool {
        self.lock().ways.host.as_deref() == Some(host)
    }

    /// Một máy đã liên kết vừa gọi tới từ `ip`, nên đường nó dùng chưa bị bỏ không.
    pub fn passed(&self, ip: IpAddr, far: bool) {
        let mut state = self.lock();
        if far {
            state.use_way(Way::Far);
        } else if let (IpAddr::V4(ip), Some(own)) = (ip, state.ways.own_address())
            && ip.octets()[..3] == own.octets()[..3]
        {
            state.use_way(Way::Own);
        }
    }

    // ------------------------------------------------------------ tin từ hai đường

    /// Chạy `f` nếu lượt mở này vẫn còn được muốn.
    fn during(&self, way: Way, turn: u64, f: impl FnOnce(&mut State)) {
        self.change(|state| {
            if state.ways.wanted(way) == Some(turn) {
                f(state);
            }
        });
    }

    fn tunnel_news(&self, turn: u64, step: tunnel::Step) {
        self.during(Way::Far, turn, |state| match step {
            tunnel::Step::Open(host) => {
                (state.ways.far, state.ways.host) = (Gate::Open, Some(host));
                if state.ways.now == Way::Far {
                    state.turn_card();
                }
            }
            tunnel::Step::Failed(snag) => state.shut_way(Way::Far, Gate::Failed(snag)),
        });
    }

    fn air_news(&self, turn: u64, step: hotspot::Step) {
        self.during(Way::Own, turn, |state| {
            let shown = state.ways.now == Way::Own;
            match step {
                hotspot::Step::Open(address) => {
                    (state.ways.own, state.ways.address) = (Gate::Open, address);
                    if shown {
                        state.turn_card();
                    }
                }
                hotspot::Step::Inside(count, address) => {
                    let came = count > state.ways.inside;
                    state.ways.inside = count;
                    state.ways.address = address.or(state.ways.address);
                    state.use_way(Way::Own);
                    // Vào được Wi-Fi rồi thì việc kế tiếp là mở trang.
                    if came && !state.ways.second {
                        state.ways.second = true;
                        if shown {
                            state.turn_card();
                        }
                    }
                }
                hotspot::Step::Failed(snag) => state.shut_way(Way::Own, Gate::Failed(snag)),
            }
        });
    }
}

/// Đường hầm và Wi-Fi đang chạy, kèm lượt mở của chúng. Do luồng nền giữ.
#[derive(Default)]
pub(super) struct Roads {
    far: Option<(u64, Tunnel)>,
    own: Option<(u64, Hotspot)>,
    looked: Option<Instant>,
}

impl Roads {
    /// Mở, đóng cho khớp với điều người dùng muốn. `port` là cổng chia sẻ khi nó đang mở.
    pub fn follow(&mut self, hub: &Arc<Hub>, port: Option<u16>) {
        self.look(hub);
        let (far, own, air) = {
            let mut state = hub.lock();
            state.shut_unused(Instant::now());
            let ways = &state.ways;
            let open = |way| ways.wanted(way).filter(|_| port.is_some());
            (open(Way::Far), open(Way::Own), ways.air.clone())
        };
        if self.far.as_ref().map(|run| run.0) != far {
            // Đóng cái cũ trước khi mở cái mới.
            self.far = None;
            if let (Some(turn), Some(port)) = (far, port) {
                let hub = hub.clone();
                let tell = move |step| hub.tunnel_news(turn, step);
                match tunnel::find() {
                    Some(exe) => self.far = Some((turn, Tunnel::start(exe, port, tell))),
                    None => tell(tunnel::Step::Failed(super::Snag::Broken)),
                }
            }
        }
        if self.own.as_ref().map(|run| run.0) != own {
            self.own = None;
            if let (Some(turn), Some(air)) = (own, air) {
                let hub = hub.clone();
                let tell = move |step| hub.air_news(turn, step);
                self.own = Some((turn, Hotspot::start(air, tell)));
            }
        }
    }

    /// Xem đã cài `cloudflared` chưa: một lần lúc đầu, rồi đều đặn khi người dùng đang ở mục đó.
    fn look(&mut self, hub: &Hub) {
        let (asked, tool) = {
            let state = hub.lock();
            let recent = |at: Option<Instant>| at.is_some_and(|at| at.elapsed() < LOOK);
            let first = state.ways.tool.is_none() && recent(state.wanted);
            (first || recent(state.ways.looking), state.ways.tool)
        };
        let due = self.looked.is_none_or(|at| at.elapsed() > LOOK);
        if asked && due {
            self.looked = Some(Instant::now());
            let found = Some(tunnel::find().is_some());
            if found != tool {
                hub.change(|state| state.ways.tool = found);
            }
        }
    }
}

#[cfg(test)]
impl Hub {
    /// Coi như đường hầm đã thông ở tên miền này.
    pub fn tunnel_for_tests(&self, host: &str) {
        self.open_way(Way::Far);
        let turn = self.lock().ways.turns[0];
        self.tunnel_news(turn, tunnel::Step::Open(host.into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> Arc<Hub> {
        let hub = Arc::<Hub>::default();
        hub.open_for_tests("192.168.1.8:47820".parse().unwrap());
        hub
    }

    fn shown(hub: &Hub) -> Option<String> {
        match hub.view().card? {
            Card::Code(link) => Some(link.url.clone()),
            Card::Shut => None,
        }
    }

    #[test]
    fn each_way_has_its_own_code() {
        let hub = open();
        assert_eq!(hub.view().card, None);
        hub.invite();
        let near = shown(&hub).unwrap();
        assert!(near.starts_with("http://192.168.1.8:47820/#c="));

        hub.choose_way(Way::Far);
        assert_eq!(hub.view().card, Some(Card::Shut), "chưa bấm thì chưa mở gì");
        assert_eq!(hub.view().ways.far, Gate::Shut);
        hub.open_way(Way::Far);
        assert_eq!((hub.view().ways.far, shown(&hub)), (Gate::Opening, None));
        let turn = hub.lock().ways.turns[0];
        hub.tunnel_news(turn, tunnel::Step::Open("a-b.trycloudflare.com".into()));
        let far = shown(&hub).unwrap();
        assert!(far.starts_with("https://a-b.trycloudflare.com/#c="));
        assert_ne!(far.split_once("#c=").unwrap().1, near.split_once("#c=").unwrap().1);

        // Quay lại mục đầu thì đường hầm vẫn mở, và về lại thì có mã ngay.
        hub.choose_way(Way::Near);
        assert!(shown(&hub).unwrap().starts_with("http://192.168.1.8"));
        assert!(hub.is_tunnel("a-b.trycloudflare.com") && !hub.is_tunnel("b.trycloudflare.com"));
        hub.choose_way(Way::Far);
        assert!(shown(&hub).unwrap().starts_with("https://a-b."));
        hub.close_way(Way::Far);
        assert!(!hub.is_tunnel("a-b.trycloudflare.com"));
        assert_eq!(hub.view().card, Some(Card::Shut));
        // Tin đến muộn của lượt đã đóng không mở lại được gì.
        hub.tunnel_news(turn, tunnel::Step::Open("a-b.trycloudflare.com".into()));
        hub.open_way(Way::Far);
        hub.tunnel_news(turn, tunnel::Step::Open("a-b.trycloudflare.com".into()));
        assert_eq!((hub.view().ways.far, hub.view().ways.host), (Gate::Opening, None));
    }

    #[test]
    fn the_second_code_follows_the_first_phone_in() {
        let hub = open();
        hub.choose_way(Way::Own);
        hub.open_way(Way::Own);
        let turn = hub.lock().ways.turns[1];
        let own = Ipv4Addr::new(10, 42, 0, 1);
        hub.air_news(turn, hotspot::Step::Open(Some(own)));
        let first = shown(&hub).unwrap();
        assert!(first.starts_with("WIFI:T:WPA;S:TomoWidget-"), "{first}");
        hub.air_news(turn, hotspot::Step::Inside(1, None));
        assert!(shown(&hub).unwrap().starts_with("http://10.42.0.1:47820/#c="));
        // Máy thứ hai cũng cần vào Wi-Fi trước.
        hub.second_step(false);
        assert_eq!(shown(&hub).unwrap(), first);
        hub.air_news(turn, hotspot::Step::Inside(2, None));
        assert!(shown(&hub).unwrap().starts_with("http://10.42.0.1:47820/#c="));
        // Điện thoại rời mạng thì mã không nhảy đi đâu.
        hub.air_news(turn, hotspot::Step::Inside(0, None));
        assert!(shown(&hub).unwrap().starts_with("http://"));
        hub.air_news(turn, hotspot::Step::Failed(Snag::Radio));
        let ways = hub.view().ways;
        assert_eq!((ways.own, ways.air, ways.inside), (Gate::Failed(Snag::Radio), None, 0));
    }

    #[test]
    fn closing_the_door_closes_every_way() {
        let hub = open();
        hub.choose_way(Way::Far);
        hub.tunnel_for_tests("a.trycloudflare.com");
        hub.open_way(Way::Own);
        hub.change(State::shut_ways);
        let ways = hub.view().ways;
        assert_eq!((ways.far, ways.own, ways.now), (Gate::Shut, Gate::Shut, Way::Near));
    }

    #[test]
    fn an_unused_tunnel_closes_itself() {
        let hub = open();
        hub.tunnel_for_tests("a.trycloudflare.com");
        let opened = Instant::now();
        std::thread::sleep(Duration::from_millis(20));
        // Có máy vừa dùng thì giờ đếm lại từ đầu.
        hub.passed([1, 2, 3, 4].into(), true);
        hub.change(|state| state.shut_unused(opened + UNUSED + Duration::from_millis(10)));
        assert_eq!(hub.view().ways.far, Gate::Open);
        hub.change(|state| state.shut_unused(Instant::now() + UNUSED * 2));
        assert_eq!((hub.view().ways.far, hub.view().ways.host), (Gate::Shut, None));
    }

    #[test]
    fn a_card_without_a_code_does_not_close_by_itself() {
        let hub = open();
        hub.choose_way(Way::Far);
        let expire = |hub: &Hub| {
            hub.change(|state| state.code.as_mut().unwrap().until = Instant::now());
            hub.tidy();
        };
        expire(&hub);
        assert_eq!(hub.view().card, Some(Card::Shut));
        hub.choose_way(Way::Near);
        expire(&hub);
        assert_eq!(hub.view().card, None);
    }
}
