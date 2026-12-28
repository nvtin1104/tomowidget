//! Bố cục và cách vẽ widget chia sẻ: ô giữa, các máy trên quỹ đạo, mã QR và hàng file.

use super::hub::{Door, Gate, Kind, Link, Snag, Step, View, Way, Ways};
use super::stage::{Ask, CHEER, CORE, Face, PLANET, Planet, REACH, Slot, Spot, Stage, WAVE};
use super::{amount, net};
use crate::i18n::{t, tf};
use crate::theme::{self, Icon};
use crate::widget::music::motion::smooth;
use crate::widget::{Values, truncated};
use eframe::egui::epaint::RectShape;
use eframe::egui::text::LayoutJob;
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke,
    StrokeKind, TextureHandle, TextureId, Vec2, lerp, pos2, vec2,
};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::path::Path;
use std::time::Instant;

pub const WIDTH: f32 = 284.;
const PAD: f32 = 12.;
/// Chiều cao phần quỹ đạo, đủ cho tên máy ở trên và dưới.
const STAGE: f32 = 184.;
const TILE: f32 = 46.;
/// Khoảng cách giữa hai ô file.
const PITCH: f32 = 65.;
/// Số ô file thấy cùng lúc.
pub const SHOWN: usize = 4;

/// Chỗ của từng phần. Trong khung thì tính bằng điểm màn hình; quanh quỹ đạo thì tính từ tâm của nó
/// ở tỉ lệ 1, đổi qua lại bằng [`Layout::at`] và [`Layout::back`].
#[derive(Clone, Debug)]
pub struct Layout {
    pub s: f32,
    pub full: Rect,
    pub head: Option<Rect>,
    pub center: Pos2,
    /// Dòng chữ dưới quỹ đạo.
    pub line: Pos2,
    pub tray: Option<Rect>,
    /// Mã QR khi đã lật xong, kể cả nền trắng.
    pub card: Rect,
}

impl Layout {
    pub fn new(v: &Values, origin: Pos2) -> Self {
        let s = v.f32("scale");
        let at = |x: f32, y: f32| origin + vec2(x, y) * s;
        let top = if v.bool("host") { 34. } else { 12. };
        let line = top + STAGE + 17.;
        let tray = v.bool("tray");
        let height = if tray { line + 14. + TILE + 16. + 9. } else { line + 16. };
        // Dưới mã QR còn địa chỉ, lời nhắc và chỗ xem cách xử lý.
        let words = 60.;
        let room = height - top - 8.;
        let side = (room - words).min(196.);
        let card = pos2(WIDTH / 2., top + (room - words) / 2.);
        Self {
            s,
            full: Rect::from_min_size(origin, vec2(WIDTH, height) * s),
            head: v.bool("host").then(|| Rect::from_min_max(at(PAD, 0.), at(WIDTH - PAD, top))),
            center: at(WIDTH / 2., top + STAGE / 2.),
            line: at(WIDTH / 2., line),
            tray: tray.then(|| {
                let left = (WIDTH - PITCH * SHOWN as f32) / 2.;
                Rect::from_min_max(at(left, line + 14.), at(WIDTH - left, height - 9.))
            }),
            card: Rect::from_center_size(at(card.x, card.y), Vec2::splat(side * s)),
        }
    }

    /// Nút chọn đường thứ `i`, xếp dọc bên trái thẻ liên kết.
    pub fn tab(&self, i: usize) -> Rect {
        let x = self.full.left() + 20.5 * self.s;
        let y = self.card.center().y + (i as f32 - 1.) * 47. * self.s - 6. * self.s;
        Rect::from_center_size(pos2(x, y), Vec2::splat(27. * self.s))
    }

    /// Thẻ khi chưa có mã QR. Không phải vuông nên ở mẫu thấp thì nó rộng hơn mã QR.
    pub fn plain(&self) -> Rect {
        let width = self.card.width().max(196. * self.s);
        Rect::from_center_size(self.card.center(), vec2(width, self.card.height()))
    }

    /// Nút trên thẻ đó.
    pub fn press(&self) -> Rect {
        let card = self.plain();
        let size = vec2(card.width() - 32. * self.s, 27. * self.s);
        let y = card.bottom() - 14. * self.s - size.y / 2.;
        Rect::from_center_size(pos2(card.center().x, y), size)
    }

    pub fn at(&self, p: Vec2) -> Pos2 {
        self.center + p * self.s
    }

    pub fn back(&self, p: Pos2) -> Vec2 {
        (p - self.center) / self.s
    }

    pub fn core(&self) -> Rect {
        Rect::from_center_size(self.center, Vec2::splat(CORE * 2. * self.s))
    }

    /// Các nút ở góc trên phải; 0 là nút cài đặt mà mọi widget đều có.
    pub fn button(&self, i: usize) -> Rect {
        let side = (self.s * 23.).clamp(18., 32.);
        let c = self.full.right_top() + vec2(-side * (0.78 + 1.06 * i as f32), side * 0.78);
        Rect::from_center_size(c, Vec2::splat(side))
    }

    /// Ô file thứ `x` khi hàng đã cuộn đi `scroll` ô.
    pub fn slot(&self, x: f32, scroll: f32) -> Option<Rect> {
        let tray = self.tray?;
        let left = tray.left() + (x - scroll + 0.5) * PITCH * self.s;
        let c = pos2(left, tray.top() + TILE / 2. * self.s);
        Some(Rect::from_center_size(c, Vec2::splat(TILE * self.s)))
    }

    /// Dấu bỏ ở góc trên phải của một ô file hay một máy.
    pub fn cross(&self, c: Pos2, half: f32) -> Rect {
        Rect::from_center_size(c + vec2(half, -half) * 0.8, Vec2::splat(16. * self.s))
    }

    /// Số thứ đang chờ chọn máy nhận, ở góc trên phải ô giữa.
    pub fn badge(&self) -> Rect {
        let c = self.center + vec2(0.72, -0.72) * CORE * self.s;
        Rect::from_center_size(c, Vec2::splat(20. * self.s))
    }

    /// Lời hỏi: khung, nút từ chối và nút đồng ý. Còn phải chờ thì chỉ có một nút, rộng cả hàng.
    pub fn bubble(&self, ask: &Ask) -> [Rect; 3] {
        let (s, w) = (self.s, self.full.width() - 16. * self.s);
        let bottom = self.full.bottom() - 8. * s;
        let tall = if ask.code().is_some() { 104. } else { 72. } * s;
        let corner = pos2(self.full.left() + 8. * s, bottom - tall);
        let frame = Rect::from_min_size(corner, vec2(w, tall));
        let half = (w - 28. * s) / 2.;
        let button = |i: f32| {
            let left = frame.left() + 10. * s + i * (half + 8. * s);
            Rect::from_min_size(pos2(left, frame.bottom() - 34. * s), vec2(half, 25. * s))
        };
        if ask.waiting() {
            return [frame, button(0.).union(button(1.)), Rect::NOTHING];
        }
        [frame, button(0.), button(1.)]
    }

    /// Chỗ của `spot` so với tâm quỹ đạo.
    pub fn spot(&self, stage: &Stage, spot: Spot) -> Option<Vec2> {
        match spot {
            Spot::Core => Some(Vec2::ZERO),
            Spot::Planet(id) => stage.planet(id).map(Planet::at),
            Spot::Slot(id) => {
                let slot = stage.slots.iter().find(|s| s.tile.id == id)?;
                self.slot(slot.x.at, stage.scroll.at).map(|r| self.back(r.center()))
            }
            Spot::At(at) => Some(at),
        }
    }
}

#[derive(Clone, Copy)]
struct Colors {
    back: Color32,
    ink: Color32,
    dim: Color32,
    accent: Color32,
    second: Color32,
    /// Nền của ô giữa và các máy, sáng hơn nền widget một bậc.
    face: Color32,
    raised: Color32,
}

impl Colors {
    fn new(v: &Values) -> Self {
        let (back, ink) = (v.color("window.background"), v.color("digits"));
        Self {
            back,
            ink,
            dim: v.color("label_color"),
            accent: v.color("accent"),
            second: v.color("second"),
            face: back.lerp_to_gamma(ink, 0.09),
            raised: back.lerp_to_gamma(ink, 0.2),
        }
    }
}

/// Hình của từng đường.
pub fn symbol(way: Way) -> Icon {
    match way {
        Way::Near => Icon::Wifi,
        Way::Far => Icon::Globe,
        Way::Own => Icon::Hotspot,
    }
}

/// Tên ngắn dưới nút chọn đường.
fn short(way: Way) -> &'static str {
    match way {
        Way::Near => "Wi-Fi",
        Way::Far => "Internet",
        Way::Own => t("Tự phát"),
    }
}

/// Tên đầy đủ của một đường.
pub fn title(way: Way) -> &'static str {
    match way {
        Way::Near => t("Cùng mạng Wi-Fi"),
        Way::Far => t("Từ mạng khác, qua Internet"),
        Way::Own => t("Máy tính tự phát Wi-Fi"),
    }
}

/// Vì sao đường này không mở được.
pub fn reason(way: Way, snag: Snag) -> &'static str {
    match (snag, way) {
        (Snag::Offline, _) => t("Máy tính không ra được Internet."),
        (Snag::Busy, _) => t("Cloudflare chưa cho mở thêm đường hầm. Hãy thử lại sau vài phút."),
        (Snag::Radio, _) => t("Máy tính không có Wi-Fi, hoặc Wi-Fi đang tắt."),
        #[cfg(windows)]
        (Snag::InUse, _) => {
            t("Wi-Fi đang bận. Nếu đang bật Điểm phát sóng di động thì hãy tắt nó.")
        }
        #[cfg(not(windows))]
        (Snag::Manager, _) => t("Máy tính cần có NetworkManager thì app mới phát Wi-Fi được."),
        (Snag::Denied, _) => t("Hệ thống không cho app phát Wi-Fi."),
        (Snag::Broken, Way::Own) => t("Không phát được Wi-Fi."),
        (Snag::Broken, _) => t("Không mở được đường hầm."),
    }
}

/// Lời trên thẻ khi chưa có mã QR, và tên nút để làm tiếp.
pub fn explain(face: &Face) -> (&'static str, Option<&'static str>) {
    match (face.way, face.gate) {
        (Way::Near, _) => (
            t("Máy tính chưa vào mạng nào. Nó có thể tự phát Wi-Fi để điện thoại vào thẳng."),
            Some(t("Tự phát Wi-Fi")),
        ),
        (Way::Far, Gate::Opening) => (t("Đang mở đường hầm"), Some(t("Hủy"))),
        (Way::Own, Gate::Opening) => (t("Đang phát Wi-Fi"), Some(t("Hủy"))),
        (Way::Far, _) if face.bare => (
            t(
                "Máy ở đâu cũng vào được, nhờ công cụ miễn phí cloudflared của Cloudflare. Chỉ cần cài một lần.",
            ),
            Some(t("Cài cloudflared")),
        ),
        (way, Gate::Failed(snag)) => (reason(way, snag), Some(t("Thử lại"))),
        (Way::Far, _) => (
            t("Máy ở đâu cũng vào được. File sẽ đi qua máy chủ của Cloudflare."),
            Some(t("Mở đường hầm")),
        ),
        (Way::Own, _) => (
            if cfg!(windows) {
                t("Điện thoại vào thẳng Wi-Fi của máy tính. Wi-Fi đang dùng có thể ngắt một lúc.")
            } else {
                t(
                    "Điện thoại vào thẳng Wi-Fi của máy tính. Wi-Fi đang dùng có thể ngắt cho tới khi ngừng phát.",
                )
            },
            Some(t("Phát Wi-Fi")),
        ),
    }
}

/// Dòng chữ dưới quỹ đạo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub text: String,
    /// Đáng chú ý hơn lời nhắc thường.
    pub strong: bool,
    /// Bấm vào được.
    pub link: bool,
}

/// Con trỏ đang ở trên phần nào, để phần đó sáng lên.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Hover {
    /// Ô file, theo mã.
    pub slot: Option<u64>,
    pub line: bool,
    /// Đường để liên kết, và việc ở chân thẻ, theo thứ tự.
    pub tab: Option<usize>,
    pub foot: Option<usize>,
    /// Nút trên thẻ.
    pub press: bool,
    pub yes: bool,
    pub no: bool,
    /// Nút dưới con trỏ làm gì. Hiện ở dòng chữ, vì ô chú thích nổi sẽ che mất widget.
    pub hint: Option<&'static str>,
}

pub struct Pen<'a> {
    p: &'a Painter,
    l: &'a Layout,
    c: Colors,
    s: f32,
    /// Hiện tên các máy.
    names: bool,
    stars: bool,
}

impl<'a> Pen<'a> {
    pub fn new(p: &'a Painter, l: &'a Layout, v: &Values) -> Self {
        Self { p, l, c: Colors::new(v), s: l.s, names: v.bool("names"), stars: v.bool("stars") }
    }

    fn faded(&self, opacity: f32) -> Painter {
        let mut p = self.p.clone();
        p.multiply_opacity(opacity.clamp(0., 1.));
        p
    }

    /// Chữ căn theo `align` tại `at`, dài quá `width` thì cắt bớt.
    fn text(
        &self,
        p: &Painter,
        at: Pos2,
        align: Align2,
        text: &str,
        (font, color, width): (FontId, Color32, f32),
    ) -> Rect {
        let galley = truncated(p, text.to_owned(), font, color, width);
        let rect = align.anchor_size(at, galley.size());
        p.galley(rect.min, galley, color);
        rect
    }

    // ------------------------------------------------------------ quỹ đạo

    /// Mọi thứ quanh ô giữa.
    pub fn orbit(&self, stage: &Stage) {
        if self.stars {
            self.starry();
        }
        // Lật sang mã QR thì quỹ đạo lùi vào nền.
        let shown = 1. - smooth(stage.flip.at * 2.);
        if shown > 0. {
            let p = self.faded(shown);
            self.path(&p, stage);
            for planet in &stage.planets {
                self.tie(&p, stage, planet);
            }
            self.papers(&p, stage);
        }
        self.core(stage);
        if shown > 0. {
            let p = self.faded(shown);
            for planet in &stage.planets {
                self.planet(&p, planet);
            }
            for wave in &stage.waves {
                let Some(at) = self.l.spot(stage, wave.spot) else { continue };
                let part = wave.age / WAVE;
                let (from, to) = match wave.spot {
                    Spot::Core => (CORE, CORE + 34.),
                    Spot::Slot(_) => (TILE * 0.4, TILE * 0.85),
                    _ => (PLANET, PLANET + 20.),
                };
                let r = lerp(from..=to, 1. - (1. - part).powi(3)) * self.s;
                let line = Stroke::new((2.2 - 1.6 * part) * self.s, self.c.accent);
                self.faded(shown * (1. - part)).circle_stroke(self.l.at(at), r, line);
            }
        }
    }

    /// Các ngôi sao nằm cố định, luôn ở đúng một chỗ.
    fn starry(&self) {
        let mut seed = 0x9E37_79B9_u32;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        };
        let inner = self.l.full.shrink(5. * self.s);
        for _ in 0..70 {
            let at = inner.min + inner.size() * vec2(next(), next());
            let bright = next();
            let r = (0.45 + 0.75 * bright * bright) * self.s;
            self.p.circle_filled(at, r, theme::tint(self.c.ink, 0.1 + 0.5 * bright * bright));
        }
    }

    fn path(&self, p: &Painter, stage: &Stage) {
        let points: Vec<_> = (0..=96)
            .map(|i| {
                let a = TAU * i as f32 / 96.;
                self.l.at(vec2(a.cos() * REACH.x, a.sin() * REACH.y))
            })
            .collect();
        let strength = 0.16 + 0.2 * stage.power.at + 0.25 * stage.open.at.max(0.);
        let line = Stroke::new(1.2 * self.s, theme::tint(self.c.ink, strength));
        let (dash, gap) = ([2. * self.s], [7. * self.s]);
        let start = stage.turn * self.s;
        p.extend(Shape::dashed_line_with_offset(&points, line, &dash, &gap, start));
    }

    /// Sợi nối từ ô giữa tới một máy.
    fn tie(&self, p: &Painter, stage: &Stage, planet: &Planet) {
        let at = planet.at();
        let (from, to) = (CORE * (1. + 0.17 * stage.open.at), at.length() - PLANET);
        if !planet.peer.online || planet.peer.near || to <= from {
            return;
        }
        let way = at.normalized();
        let busy = if planet.peer.running { 0.35 } else { 0. };
        let strength = 0.22 + busy + 0.5 * planet.lit.at;
        let line =
            Stroke::new((1.2 + planet.lit.at) * self.s, theme::tint(self.c.accent, strength));
        p.line_segment([self.l.at(way * from), self.l.at(way * to)], line);
    }

    fn papers(&self, p: &Painter, stage: &Stage) {
        for paper in &stage.papers {
            let ends = (self.l.spot(stage, paper.from), self.l.spot(stage, paper.to));
            let (Some(part), (Some(from), Some(to))) = (paper.part(), ends) else { continue };
            let t = smooth(part);
            let way = to - from;
            let middle = from + way / 2. + vec2(-way.y, way.x) * paper.bend * 2.;
            let at = lerp(lerp(from..=middle, t)..=lerp(middle..=to, t), t);
            let size = 0.65 + 0.35 * (part * PI).sin();
            let clear = (part * 6.).min((1. - part) * 5.).clamp(0., 1.);
            let receiving = matches!(paper.from, Spot::Planet(_));
            let color = if receiving { self.c.second } else { self.c.accent };
            let turn = paper.bend * 3. * (part * PI).cos();
            sheet(p, self.l.at(at), size * self.s, theme::tint(color, clear), turn);
        }
    }

    fn planet(&self, p: &Painter, planet: &Planet) {
        let (c, s) = (self.c, self.s);
        let size = planet.size.at.max(0.);
        let p = &{
            let mut p = p.clone();
            p.multiply_opacity(size.min(1.));
            p
        };
        let (at, r) = (self.l.at(planet.at()), PLANET * size * s);
        let peer = &planet.peer;
        if planet.lit.at > 0. {
            glow(p, at, r * 2.1, theme::tint(c.accent, 0.3 * planet.lit.at));
        }
        let fill = c.face.lerp_to_gamma(c.raised, planet.lit.at);
        p.circle_filled(at, r, theme::tint(fill, if peer.near { 0.7 } else { 1. }));
        let edge = if peer.online { theme::tint(c.accent, 0.6) } else { theme::tint(c.dim, 0.5) };
        let edge = Stroke::new(1.3 * s, edge.lerp_to_gamma(c.accent, planet.lit.at));
        if peer.near {
            // Chưa liên kết thì viền đứt.
            p.extend(Shape::dashed_line(&arc(at, r, 1.), edge, 3.2 * s, 3. * s));
        } else {
            p.circle_stroke(at, r, edge);
        }

        // Vòng tiến độ chạy tiếp cho tròn rồi mới mờ đi.
        let left = (CHEER - planet.cheer) / CHEER;
        let ring = if peer.sending.is_some() { 1. } else { (left * 2.).min(1.) };
        if ring > 0. {
            let mut p = p.clone();
            p.multiply_opacity(ring);
            let wide = Stroke::new(2.4 * s, theme::tint(c.accent, 0.18));
            p.circle_stroke(at, r + 3.6 * s, wide);
            let line = Stroke::new(2.4 * s, c.accent);
            p.add(Shape::line(arc(at, r + 3.6 * s, planet.ring.at), line));
        }
        let check = (left * 6.).min((1. - left) * 8.).clamp(0., 1.);
        let known = peer.online && !peer.near;
        let color = if known { c.ink } else { c.dim.lerp_to_gamma(c.ink, planet.lit.at) };
        let icon = face(peer.kind);
        theme::draw_icon(p, at, r * 0.5, icon, theme::tint(color, 1. - check));
        if check > 0. {
            theme::draw_icon(p, at, r * 0.45 * check, Icon::Check, theme::tint(c.accent, check));
        }
        if self.names {
            let off = r + (4. + 3.6 * ring) * s;
            let (y, align) = if planet.upper() {
                (at.y - off, Align2::CENTER_BOTTOM)
            } else {
                (at.y + off, Align2::CENTER_TOP)
            };
            // Máy ở hai bên thì tên không được tràn ra ngoài khung.
            let room = (at.x - self.l.full.left()).min(self.l.full.right() - at.x) - 5. * s;
            let look = (theme::body(10.5 * s), color, (room * 2.).min(92. * s));
            self.text(p, pos2(at.x, y), align, &peer.name, look);
        }
    }

    fn core(&self, stage: &Stage) {
        let (c, s) = (self.c, self.s);
        let (open, power, lit) = (stage.open.at, stage.power.at.clamp(0., 1.), stage.lit.at);
        let flip = stage.flip.at.clamp(0., 1.);
        let grown = smooth(flip);
        let at = self.l.center.lerp(self.l.card.center(), grown);
        // Quay quanh trục đứng: bề ngang hẹp dần rồi mở ra ở mặt sau.
        let squash = (PI * flip).cos().abs() * (PI * stage.spin).cos().abs();
        let r = CORE * (1. + 0.17 * open + 0.03 * lit) * s;
        let half = lerp(r..=self.l.card.height() / 2., grown);
        if flip >= 0.5 {
            let card = Rect::from_center_size(at, vec2(squash, 1.) * half * 2.);
            match &stage.face {
                Some(Face { link: Some(link), .. }) => self.qr(link, card, squash),
                Some(face) => {
                    let wide = self.l.plain().width() / self.l.card.width();
                    let card = Rect::from_center_size(at, card.size() * vec2(wide, 1.));
                    self.plain_face(stage, face, card, squash);
                }
                None => {}
            }
            return;
        }
        let strength = 0.1 * power + 0.2 * open.max(0.) + 0.05 * lit;
        glow(self.p, at, r * 1.75, theme::tint(c.accent, strength * squash));
        let size = vec2(half * squash, half);
        let face = c.face.lerp_to_gamma(c.raised, (0.6 * open + 0.5 * lit).clamp(0., 1.));
        self.p.add(Shape::ellipse_filled(at, size, face));
        let edge = theme::tint(c.dim, 0.6)
            .lerp_to_gamma(theme::tint(c.accent, 0.5 + 0.5 * open.clamp(0., 1.)), power);
        let edge = Stroke::new((1.4 + 0.8 * open.max(0.)) * s, edge);
        self.p.add(Shape::ellipse_stroke(at, size, edge));
        let p = &self.faded(1. - flip * 2.);
        if open > 0.02 {
            // Vòng trong quay theo để thấy ô này đang chờ nhận.
            let inner = half - 6. * s;
            let line = Stroke::new(1.4 * s, theme::tint(c.accent, 0.7 * open.min(1.)));
            for i in 0..12 {
                let a = TAU * i as f32 / 12. + stage.time * 0.9;
                let points = (0..=4).map(|j| {
                    let a = a + 0.26 * j as f32 / 4.;
                    at + vec2(a.cos() * inner * squash, a.sin() * inner)
                });
                p.add(Shape::line(points.collect(), line));
            }
        }
        if power < 0.5 {
            let color = c.dim.lerp_to_gamma(c.ink, lit);
            theme::draw_icon(p, at, 13. * s, Icon::Power, theme::tint(color, 1. - power * 2.));
            return;
        }
        let color = theme::tint(c.accent, power * 2. - 1.);
        let bob = (stage.time * 7.).sin() * 2.4 * open.clamp(0., 1.);
        self.inbox(p, at, color, bob);
    }

    /// Số thứ đang chờ. Con trỏ ở trên thì thành dấu bỏ.
    pub fn badge(&self, waiting: usize, hovered: bool) {
        let (rect, c) = (self.l.badge(), self.c);
        let ink = theme::contrast(c.accent);
        self.p.circle_filled(rect.center(), rect.width() / 2., c.accent);
        if hovered {
            theme::draw_icon(self.p, rect.center(), rect.width() * 0.2, Icon::Close, ink);
        } else {
            let look = (theme::semibold(11. * self.s), ink, rect.width());
            let text = waiting.min(99).to_string();
            self.text(self.p, rect.center(), Align2::CENTER_CENTER, &text, look);
        }
    }

    /// Mũi tên rơi vào khay.
    fn inbox(&self, p: &Painter, c: Pos2, color: Color32, bob: f32) {
        let r = 13. * self.s;
        let line = |points: &[(f32, f32)], down: f32| {
            let points = points.iter().map(|&(x, y)| c + vec2(x * r, y * r + down)).collect();
            p.add(Shape::line(points, Stroke::new(2. * self.s, color)));
        };
        let down = bob * self.s;
        line(&[(0., -0.95), (0., 0.28)], down);
        line(&[(-0.45, -0.15), (0., 0.3), (0.45, -0.15)], down);
        line(&[(-0.9, 0.3), (-0.9, 0.85), (0.9, 0.85), (0.9, 0.3)], 0.);
    }

    // ------------------------------------------------------------ mã QR

    fn qr(&self, link: &Link, card: Rect, squash: f32) {
        // Luôn ô đen trên nền trắng, vì máy ảnh của điện thoại đọc chắc nhất.
        let ink = Color32::from_gray(0x12);
        let s = self.s;
        self.p.rect_filled(card, 12. * s, Color32::WHITE);
        // Viền trắng quanh mã phải rộng khoảng bốn ô, tính cả phần dư khi làm tròn.
        let modules = link.side as f32 + 7.;
        let pixel = 1. / self.p.pixels_per_point();
        let still = squash > 0.999;
        let mut cell = card.height() / modules;
        let mut start = card.center() - Vec2::splat(cell * link.side as f32 / 2.);
        if still {
            // Mỗi ô tròn số điểm ảnh thì cạnh mới sắc.
            cell = (cell / pixel).floor().max(1.) * pixel;
            start = card.center() - Vec2::splat(cell * link.side as f32 / 2.);
            start = ((start.to_vec2() / pixel).round() * pixel).to_pos2();
        }
        let x = |x: f32| card.center().x + (start.x + x * cell - card.center().x) * squash;
        let mut mesh = Mesh::default();
        for (row, cells) in link.cells.chunks(link.side.max(1)).enumerate() {
            let y = start.y + row as f32 * cell;
            let mut from = None;
            // Các ô liền nhau trong một hàng gộp thành một vạch.
            for (col, dark) in cells.iter().copied().chain([false]).enumerate() {
                match (from, dark) {
                    (None, true) => from = Some(col),
                    (Some(first), false) => {
                        let (a, b) = (pos2(x(first as f32), y), pos2(x(col as f32), y + cell));
                        mesh.add_colored_rect(Rect::from_min_max(a, b), ink);
                        from = None;
                    }
                    _ => {}
                }
            }
        }
        self.p.add(mesh);
        // Vòng đếm ngược chạy quanh mã.
        let whole = (link.until - link.from).as_secs_f32().max(1.);
        let left = link.until.saturating_duration_since(Instant::now()).as_secs_f32() / whole;
        let p = self.faded(squash);
        let around = card.expand(5. * s);
        let line = |color| Stroke::new(2.2 * s, color);
        let track = theme::tint(self.c.ink, 0.12);
        p.add(Shape::line(rim(around, 16. * s, 1.), line(track)));
        p.add(Shape::line(rim(around, 16. * s, left), line(self.c.accent)));
    }

    /// Thẻ khi chưa có mã QR: một hình cho thấy đường này đi thế nào, và một câu giải thích.
    fn plain_face(&self, stage: &Stage, face: &Face, card: Rect, squash: f32) {
        let (c, s) = (self.c, self.s);
        self.p.rect(card, 12. * s, c.face, theme::hairline(), StrokeKind::Inside);
        // Chữ không ép theo được nên mờ đi trong lúc thẻ quay.
        let p = &self.faded((squash - 0.7) / 0.3);
        let (words, button) = explain(face);
        let busy = face.gate == Gate::Opening;
        let failed = matches!(face.gate, Gate::Failed(_));
        let bottom = if button.is_some() { self.l.press().top() } else { card.bottom() };
        let look = (theme::body(11. * s), c.ink);
        let room = self.l.plain().width() - 24. * s;
        let mut job = LayoutJob::simple(words.to_owned(), look.0, look.1, room);
        job.halign = Align::Center;
        let text = p.layout_job(job);
        // Lúc chờ có sóng lan quanh hình nên chữ phải đứng xa hơn.
        let gap = if busy { 24. } else { 10. } * s;
        // Hình và chữ đứng giữa phần còn lại trên nút.
        let spare = bottom - card.top() - gap - text.size().y - 12. * s;
        let icon = (spare / 2.).clamp(8. * s, 15. * s);
        let tall = icon * 2. + gap + text.size().y;
        let top = card.top() + ((bottom - card.top() - tall) / 2.).max(6. * s);
        let at = pos2(card.center().x, top + icon);
        let color = if failed { c.dim } else { c.accent };
        if busy {
            // Sóng lan ra liên tục trong lúc chờ.
            for i in 0..3 {
                let age = (stage.wait * 0.7 + i as f32 / 3.).fract();
                let r = icon * (0.9 + 1.5 * age);
                let fade = theme::tint(c.accent, 0.5 * (1. - age) * age.min(0.15) / 0.15);
                p.circle_stroke(at, r, Stroke::new(1.4 * s, fade));
            }
        }
        theme::draw_icon(p, at, if busy { icon * 0.7 } else { icon }, symbol(face.way), color);
        p.galley(pos2(card.center().x, top + icon * 2. + gap), text, c.ink);
    }

    /// Nút trên thẻ. Đang mở dở thì nó chỉ để hủy, nên không cần nổi.
    pub fn press(&self, stage: &Stage, face: &Face, hovered: bool) {
        let Some(name) = explain(face).1 else { return };
        let (c, s, rect) = (self.c, self.s, self.l.press());
        let p = &self.faded((stage.flip.at - 0.8) / 0.2 * (1. - stage.spin * 4.).max(0.));
        let main = face.gate != Gate::Opening;
        let lift = |color: Color32| color.lerp_to_gamma(c.ink, if hovered { 0.14 } else { 0. });
        let fill = lift(if main { c.accent } else { c.raised });
        let ink = if main { theme::contrast(c.accent) } else { c.ink };
        p.rect_filled(rect, 7. * s, fill);
        let look = (theme::semibold(11.5 * s), ink, rect.width() - 12. * s);
        self.text(p, rect.center(), Align2::CENTER_CENTER, name, look);
    }

    /// Các đường để chọn, bên trái thẻ. Đường đang mở có một chấm sáng.
    pub fn tabs(&self, stage: &Stage, ways: &Ways, hover: Hover) {
        let (c, s) = (self.c, self.s);
        let p = &self.faded(smooth(stage.flip.at * 2. - 1.));
        for (i, way) in Way::ALL.into_iter().enumerate() {
            let (rect, now) = (self.l.tab(i), way == ways.now);
            let (at, r) = (rect.center(), rect.width() / 2.);
            let lit = now || hover.tab == Some(i);
            let fill = if now { c.face.lerp_to_gamma(c.accent, 0.22) } else { c.face };
            p.circle_filled(at, r, if lit && !now { c.raised } else { fill });
            let edge = if now { c.accent } else { theme::tint(c.dim, 0.35) };
            p.circle_stroke(at, r, Stroke::new(if now { 1.4 } else { 1. } * s, edge));
            let ink = if now { c.accent } else { theme::tint(c.ink, 0.8) };
            theme::draw_icon(p, at, r * 0.47, symbol(way), ink);
            if way != Way::Near && ways.gate(way) == Gate::Open {
                let dot = at + vec2(0.72, -0.72) * r;
                p.circle_filled(dot, 4.4 * s, c.back);
                p.circle_filled(dot, 3. * s, c.accent);
            }
            let color = if lit { c.ink } else { c.dim };
            let look = (theme::body(9. * s), color, 41. * s);
            let at = pos2(at.x, rect.bottom() + 7. * s);
            self.text(p, at, Align2::CENTER_CENTER, short(way), look);
        }
    }

    /// Ba dòng dưới thẻ: tên hay địa chỉ, lời nhắc, và những việc làm được. Trả về chỗ của hai mũi
    /// tên (khi có nhiều địa chỉ) và của từng việc.
    pub fn card_words(
        &self,
        stage: &Stage,
        [address, say]: [&str; 2],
        feet: &[&str],
        many: bool,
        hover: Hover,
    ) -> ([Rect; 2], Vec<Rect>) {
        let (c, s) = (self.c, self.s);
        let p = &self.faded(smooth(stage.flip.at * 2. - 1.));
        let (x, y) = (self.l.full.center().x, self.l.card.bottom() + 15. * s);
        let width = self.l.full.width() - 24. * s;
        let look = |size: f32, color| (theme::body(size * s), color, width);
        let at = self.text(p, pos2(x, y), Align2::CENTER_CENTER, address, look(11., c.ink));
        let arrow = |x: f32| Rect::from_center_size(pos2(x, y), Vec2::splat(18. * s));
        let arrows = [arrow(at.left() - 14. * s), arrow(at.right() + 14. * s)];
        if many {
            theme::draw_icon(p, arrows[0].center(), 4. * s, Icon::Back, c.dim);
            theme::draw_icon(p, arrows[1].center(), 4. * s, Icon::Next, c.dim);
        }
        self.text(p, pos2(x, y + 16. * s), Align2::CENTER_CENTER, say, look(11., c.dim));
        // Các việc đứng cạnh nhau, cả hàng nằm giữa.
        let (font, gap) = (theme::body(11. * s), 18. * s);
        let room = (width - gap * (feet.len().max(1) - 1) as f32) / feet.len().max(1) as f32;
        let texts: Vec<_> = feet
            .iter()
            .enumerate()
            .map(|(i, foot)| {
                let color = if hover.foot == Some(i) { c.ink } else { c.accent };
                (truncated(p, (*foot).to_owned(), font.clone(), color, room), color)
            })
            .collect();
        let whole: f32 = texts.iter().map(|(text, _)| text.size().x + gap).sum::<f32>() - gap;
        let mut left = x - whole / 2.;
        let mut spots = Vec::new();
        for (text, color) in texts {
            let rect = Align2::LEFT_CENTER.anchor_size(pos2(left, y + 33. * s), text.size());
            left = rect.right() + gap;
            p.galley(rect.min, text, color);
            let under = Stroke::new(0.8 * s, theme::tint(color, 0.6));
            p.hline(rect.x_range(), rect.bottom(), under);
            spots.push(rect.expand2(vec2(6., 3.) * s));
        }
        (arrows, spots)
    }

    // ------------------------------------------------------------ chữ

    /// Tên máy này, và dấu cho biết nó đang mở ra Internet hay đang phát Wi-Fi; `right` là chỗ các
    /// nút bắt đầu.
    pub fn head(&self, view: &View, right: f32) {
        let (c, s) = (self.c, self.s);
        let corner = self.l.full.left_top() + vec2(16., 17.) * s;
        let mut at = self.l.head.map_or(corner, |head| pos2(head.left() + 4. * s, corner.y));
        if self.l.head.is_some() {
            let on = matches!(view.door, Door::Open(_));
            let color = if on { c.accent } else { theme::tint(c.dim, 0.6) };
            self.p.circle_filled(at, 3.6 * s, color);
            at.x += 10. * s;
        }
        // Thẻ liên kết đang mở thì các nút trên đó đã cho biết đường nào đang mở.
        let covered = self.l.head.is_none() && view.card.is_some();
        for way in [Way::Far, Way::Own].into_iter().filter(|_| !covered) {
            if view.ways.gate(way) == Gate::Open {
                let place = pos2(at.x + 5. * s, at.y);
                theme::draw_icon(self.p, place, 5.4 * s, symbol(way), c.accent);
                at.x += 16. * s;
            }
        }
        if self.l.head.is_none() {
            return;
        }
        let look = (theme::semibold(12. * s), c.ink, right - at.x - 6. * s);
        self.text(self.p, at, Align2::LEFT_CENTER, &net::host_name(), look);
    }

    /// Dòng chữ dưới quỹ đạo. Trả về chỗ của nó để bấm.
    pub fn line(&self, stage: &Stage, line: &Line, hover: Hover) -> Rect {
        let (c, s) = (self.c, self.s);
        // Lời hỏi trượt lên đè vào dòng này nên nó nhường chỗ.
        let p = &self.faded(1. - smooth(stage.flip.at * 2.) - smooth(stage.bubble.at * 2.));
        let color = match (line.strong, line.link && hover.line) {
            (_, true) => c.accent,
            (true, _) => c.ink,
            _ => c.dim,
        };
        let look = (theme::body(11.5 * s), color, self.l.full.width() - 20. * s);
        let rect = self.text(p, self.l.line, Align2::CENTER_CENTER, &line.text, look);
        if line.link {
            let under = Stroke::new(0.8 * s, theme::tint(color, 0.5));
            p.hline(rect.x_range(), rect.bottom(), under);
        }
        rect.expand2(vec2(8., 3.) * s)
    }

    // ------------------------------------------------------------ hàng file

    pub fn tray(&self, stage: &mut Stage, hover: Hover) {
        let Some(tray) = self.l.tray else { return };
        let (c, s) = (self.c, self.s);
        let clear = 1. - smooth(stage.flip.at * 2.);
        if clear <= 0. {
            return;
        }
        let clip = tray.expand2(vec2(4., 8.) * s).intersect(self.p.clip_rect());
        let p = &self.faded(clear).with_clip_rect(clip);
        if stage.slots.is_empty() {
            // Các ô trống cho biết file nhận được sẽ nằm ở đây.
            for i in 0..SHOWN {
                let Some(rect) = self.l.slot(i as f32, 0.) else { return };
                let line = Stroke::new(1. * s, theme::tint(c.ink, 0.13));
                let dashes =
                    Shape::dashed_line(&rim(rect.shrink(3. * s), 8. * s, 1.), line, 3. * s, 4. * s);
                p.extend(dashes);
            }
            return;
        }
        let scroll = stage.scroll.at;
        for slot in &mut stage.slots {
            let x = slot.x.at - scroll;
            if !(-1. ..=SHOWN as f32).contains(&x) {
                continue;
            }
            let Some(cell) = self.l.slot(slot.x.at, scroll) else { return };
            // Ô đang trôi ra khỏi hàng thì mờ đi.
            let out = (-x).max(x - (SHOWN as f32 - 1.)).clamp(0., 1.);
            let texture = slot.texture(p.ctx()).map(TextureHandle::id);
            let mut p = p.clone();
            p.multiply_opacity((1. - out) * slot.size.at.clamp(0., 1.));
            self.slot(&p, cell, slot, texture, hover.slot == Some(slot.tile.id));
        }
        // Còn file ở hai bên.
        let more = stage.slots.len() > stage.first + SHOWN;
        let y = tray.top() + TILE / 2. * s;
        for (show, x, icon) in [
            (stage.first > 0, tray.left() - 5. * s, Icon::Back),
            (more, tray.right() + 5. * s, Icon::Next),
        ] {
            if show {
                let p = &self.faded(clear);
                theme::draw_icon(p, pos2(x, y), 4. * s, icon, c.dim);
            }
        }
    }

    fn slot(
        &self,
        p: &Painter,
        cell: Rect,
        slot: &Slot,
        texture: Option<TextureId>,
        hovered: bool,
    ) {
        let (c, s) = (self.c, self.s);
        let tile = &slot.tile;
        let size = slot.size.at.max(0.05) * if hovered { 1.05 } else { 1. };
        let rect = Rect::from_center_size(cell.center(), cell.size() * size);
        let radius = 8. * s;
        if tile.count > 1 {
            // Nhiều thứ thì thấy thêm một lớp phía sau.
            let behind = rect.translate(vec2(3.5, -3.5) * s).shrink(1.5 * s);
            p.rect_filled(behind, radius, c.back.lerp_to_gamma(c.ink, 0.28));
        }
        p.rect_filled(rect, radius, if hovered { c.raised } else { c.face });
        match texture {
            Some(id) => {
                let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
                let round = CornerRadius::same(radius as u8);
                let shape = RectShape::filled(rect, round, Color32::WHITE);
                p.add(shape.with_round_to_pixels(false).with_texture(id, uv));
            }
            None if tile.folder => {
                theme::draw_icon(p, rect.center(), 11. * s * size, Icon::Folder, c.ink);
            }
            None => {
                self.named_sheet(p, rect.center(), size, &tile.name);
            }
        }
        let edge = theme::tint(c.ink, if hovered { 0.5 } else { 0.12 });
        p.rect_stroke(rect, radius, Stroke::new(1. * s, edge), StrokeKind::Inside);

        let failed = matches!(tile.step, Step::Failed(_));
        if tile.step == Step::Running || failed {
            p.rect_filled(rect, radius, theme::tint(c.back, 0.62));
        }
        if tile.step == Step::Running {
            let (at, r) = (rect.center(), 13. * s);
            p.circle_stroke(at, r, Stroke::new(2.6 * s, theme::tint(c.second, 0.25)));
            p.add(Shape::line(arc(at, r, slot.ring.at), Stroke::new(2.6 * s, c.second)));
        } else if failed {
            theme::draw_icon(p, rect.center(), 6. * s, Icon::Close, c.ink);
        }
        let left = (CHEER - slot.cheer) / CHEER;
        let badge = rect.right_bottom() - vec2(5., 5.) * s;
        if left > 0. {
            let pop = (left * 6.).min((1. - left) * 8.).clamp(0., 1.);
            p.circle_filled(badge, 8.5 * s * pop, c.second);
            let color = theme::contrast(c.second);
            theme::draw_icon(p, badge, 3.8 * s * pop, Icon::Check, color);
        } else if tile.count > 1 {
            let text = tile.count.min(999).to_string();
            let galley = p.layout_no_wrap(text, theme::semibold(9. * s), c.back);
            let half = vec2(galley.size().x + 7. * s, 14. * s).max(Vec2::splat(14. * s));
            let pill =
                Rect::from_min_size(badge + vec2(5., 5.) * s - half + vec2(3., 3.) * s, half);
            p.rect_filled(pill, 7. * s, c.ink);
            p.galley(pill.center() - galley.size() / 2., galley, c.back);
        }
        let at = pos2(cell.center().x, cell.bottom() + 3. * s);
        let color = if hovered { c.ink } else { c.dim };
        let look = (theme::body(9.5 * s), color, (PITCH - 5.) * s);
        self.text(p, at, Align2::CENTER_TOP, &tile.name, look);
    }

    /// Tờ giấy có ghi đuôi file.
    fn named_sheet(&self, p: &Painter, c: Pos2, size: f32, name: &str) {
        let s = self.s * size;
        sheet(p, c, 2.35 * s, theme::tint(self.c.ink, 0.82), 0.);
        let kind = Path::new(name).extension().unwrap_or_default().to_string_lossy();
        if (1..=4).contains(&kind.chars().count()) {
            let look = (theme::semibold(7.5 * s), self.c.back, 22. * s);
            let at = c + vec2(0., 4. * s);
            self.text(p, at, Align2::CENTER_CENTER, &kind.to_uppercase(), look);
        }
    }

    /// Dấu bỏ hiện khi con trỏ ở trên một ô file hay một máy.
    pub fn cross(&self, rect: Rect, hovered: bool) {
        let c = self.c;
        let fill = if hovered { c.ink } else { c.back.lerp_to_gamma(c.ink, 0.35) };
        self.p.circle_filled(rect.center(), rect.width() / 2., fill);
        let color = if hovered { c.back } else { c.ink };
        theme::draw_icon(self.p, rect.center(), rect.width() * 0.2, Icon::Close, color);
    }

    // ------------------------------------------------------------ lời hỏi

    pub fn bubble(&self, stage: &Stage, hover: Hover) {
        let (Some(ask), shown) = (&stage.ask, stage.bubble.at) else { return };
        if shown <= 0.01 {
            return;
        }
        let (c, s) = (self.c, self.s);
        let p = &self.faded(shown);
        let down = vec2(0., (1. - shown) * 26. * s);
        let [frame, no, yes] = self.l.bubble(ask).map(|r| r.translate(down));
        // Nền đặc để che hẳn những gì bên dưới.
        let fill = c.back.lerp_to_gamma(c.ink, 0.14);
        let line = Stroke::new(1. * s, theme::tint(c.accent, 0.6));
        p.rect(frame, 12. * s, fill, line, StrokeKind::Inside);
        let (icon, say, about) = match ask {
            Ask::Guest(guest) => {
                let about = match guest.code {
                    Some(_) => t("Chỉ cho phép khi máy kia hiện đúng số này").to_owned(),
                    None => guest.ip.to_string(),
                };
                (face(guest.kind), tf("{} muốn kết nối", &guest.name), about)
            }
            Ask::Meet(meet) => {
                let (say, about) = match (&meet.code, meet.sure) {
                    (None, _) => (tf("Đang gọi {}", &meet.name), ""),
                    (_, false) => {
                        (tf("So số với {}", &meet.name), t("Hai màn hình phải hiện cùng một số"))
                    }
                    (_, true) => (tf("Chờ {} cho phép", &meet.name), ""),
                };
                (face(meet.kind), say, about.to_owned())
            }
            Ask::Files(tile) => {
                let what = match (tile.count, tile.folder) {
                    (1, _) => tile.name.clone(),
                    (n, _) => tf("{} mục", n),
                };
                let about = format!("{what} · {}", amount(tile.size));
                (Icon::Inbox, tf("{} muốn gửi file", &tile.sender), about)
            }
        };
        let at = frame.left_top() + vec2(20., 19.) * s;
        theme::draw_icon(p, at, 7.5 * s, icon, c.accent);
        let x = frame.left() + 36. * s;
        let width = frame.right() - x - 10. * s;
        let look = (theme::semibold(12. * s), c.ink, width);
        let at = pos2(x, frame.top() + 6. * s);
        let title = self.text(p, at, Align2::LEFT_TOP, &say, look);
        let look = (theme::body(10. * s), c.dim, width);
        self.text(p, pos2(x, title.bottom() - 1. * s), Align2::LEFT_TOP, &about, look);
        if let Some(code) = ask.code() {
            let look = (theme::semibold(23. * s), c.accent, frame.width() - 20. * s);
            let at = pos2(frame.center().x, no.top() - 21. * s);
            self.text(p, at, Align2::CENTER_CENTER, &spaced(code), look);
        }
        let label = |rect: Rect, text: &str, color: Color32| {
            let look = (theme::semibold(11.5 * s), color, rect.width() - 8. * s);
            self.text(p, rect.center(), Align2::CENTER_CENTER, text, look);
        };
        let round = 7. * s;
        let line = Stroke::new(1. * s, theme::tint(c.ink, if hover.no { 0.6 } else { 0.25 }));
        p.rect_stroke(no, round, line, StrokeKind::Inside);
        let [refuse, accept] = words(ask);
        label(no, refuse, c.ink);
        if ask.waiting() {
            return;
        }
        let fill = if hover.yes { c.accent.lerp_to_gamma(c.ink, 0.25) } else { c.accent };
        p.rect_filled(yes, round, fill);
        label(yes, accept, theme::contrast(fill));
    }
}

/// Chữ trên hai nút của lời hỏi.
pub fn words(ask: &Ask) -> [&'static str; 2] {
    match ask {
        Ask::Guest(_) => [t("Từ chối"), t("Cho phép")],
        Ask::Meet(_) if ask.waiting() => [t("Hủy"), ""],
        Ask::Meet(_) => [t("Khác nhau"), t("Giống nhau")],
        Ask::Files(_) => [t("Từ chối"), t("Nhận")],
    }
}

pub fn face(kind: Kind) -> Icon {
    match kind {
        Kind::Phone => Icon::Phone,
        Kind::Tablet => Icon::Tablet,
        Kind::Computer => Icon::Computer,
    }
}

/// Tách sáu chữ số làm hai nhóm cho dễ đọc.
pub fn spaced(code: &str) -> String {
    let (left, right) = code.split_at_checked(3).unwrap_or((code, ""));
    format!("{left} {right}")
}

/// Tờ giấy gấp góc. Ở cỡ 1 nó cao 12 điểm.
fn sheet(p: &Painter, c: Pos2, size: f32, color: Color32, turn: f32) {
    let (sin, cos) = turn.sin_cos();
    let at = |(x, y): (f32, f32)| c + vec2(x * cos - y * sin, x * sin + y * cos) * size;
    let points = [(-4.6, -6.), (1.6, -6.), (4.6, -3.), (4.6, 6.), (-4.6, 6.)];
    p.add(Shape::convex_polygon(points.map(at).to_vec(), color, Stroke::NONE));
}

/// Phần đầu của vòng tròn, bắt đầu từ đỉnh.
fn arc(c: Pos2, r: f32, part: f32) -> Vec<Pos2> {
    let part = part.clamp(0., 1.);
    let steps = (part * 48.).ceil().max(1.) as usize;
    (0..=steps)
        .map(|i| {
            let a = part * TAU * i as f32 / steps as f32 - FRAC_PI_2;
            c + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

/// Phần đầu của đường viền bo góc, đi theo chiều kim đồng hồ từ giữa cạnh trên.
fn rim(rect: Rect, radius: f32, part: f32) -> Vec<Pos2> {
    let mut points = vec![rect.center_top()];
    for (corner, turn) in [
        (rect.right_top() + vec2(-radius, radius), -FRAC_PI_2),
        (rect.right_bottom() - vec2(radius, radius), 0.),
        (rect.left_bottom() + vec2(radius, -radius), FRAC_PI_2),
        (rect.left_top() + vec2(radius, radius), PI),
    ] {
        points.extend((0..=8).map(|i| {
            let a = turn + FRAC_PI_2 * i as f32 / 8.;
            corner + vec2(a.cos(), a.sin()) * radius
        }));
    }
    points.push(rect.center_top());
    let length: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = length * part.clamp(0., 1.);
    let mut out = vec![points[0]];
    for pair in points.windows(2) {
        let step = pair[0].distance(pair[1]);
        if step >= left {
            out.push(pair[0].lerp(pair[1], if step > 0. { left / step } else { 0. }));
            break;
        }
        left -= step;
        out.push(pair[1]);
    }
    out
}

/// Vệt sáng tròn mờ dần ra ngoài.
fn glow(p: &Painter, c: Pos2, r: f32, color: Color32) {
    const SIDES: u32 = 48;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, color);
    // Hai vòng để độ sáng giảm theo đường cong, không thành hình nón.
    for (far, left) in [(0.55, 0.42), (1., 0.)] {
        for i in 0..SIDES {
            let a = TAU * i as f32 / SIDES as f32;
            mesh.colored_vertex(c + vec2(a.cos(), a.sin()) * r * far, theme::tint(color, left));
        }
    }
    for i in 0..SIDES {
        let next = (i + 1) % SIDES;
        mesh.add_triangle(0, 1 + i, 1 + next);
        mesh.add_triangle(1 + i, 1 + SIDES + i, 1 + next);
        mesh.add_triangle(1 + next, 1 + SIDES + i, 1 + SIDES + next);
    }
    p.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rim_stops_where_told() {
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(100., 60.));
        let whole = rim(rect, 10., 1.);
        assert!(whole.last().unwrap().distance(rect.center_top()) < 0.01);
        let quarter = rim(rect, 10., 0.25);
        assert!(quarter.last().unwrap().distance(rect.right_center()) < 6.);
        assert_eq!(rim(rect, 10., 0.), vec![rect.center_top(); 2]);
        assert!(whole.iter().all(|p| rect.expand(0.01).contains(*p)));
    }
}
