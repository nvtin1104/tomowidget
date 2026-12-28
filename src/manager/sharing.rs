//! Phần dùng chung của các widget chia sẻ trên trang tùy chỉnh: công tắc, thư mục nhận, các máy
//! đã liên kết, và chỉ dẫn khi máy khác không vào được.

use super::{heading, switch_row};
use crate::app::Shared;
use crate::i18n::{t, tf};
use crate::platform;
use crate::theme::{self, Icon, colors};
use crate::widget::Values;
use crate::widget::share::firewall::{self, Wall};
use crate::widget::share::hub::{Door, Gate, PORT, Peer, View, Way, hub};
use crate::widget::share::orbit::{face, reason, spaced, symbol, title};
use crate::widget::share::{settings, tunnel};
use eframe::egui::{self, Align, Align2, Id, Label, Layout, RichText, Sense, TextEdit, Ui, vec2};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

const ID: &str = "share";

/// Hộp thoại chọn thư mục chạy ở luồng riêng.
enum Picking {
    No,
    Open,
    Done(PathBuf),
}

static PICKING: Mutex<Picking> = Mutex::new(Picking::No);

pub fn page(shared: &Shared, ui: &mut Ui, values: &Values) {
    let view = hub().view();
    let on = values.bool(settings::ON);
    heading(ui, t("Chia sẻ file"));
    theme::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        switches(shared, ui, values, &view);
        ui.separator();
        folder(shared, ui, values);
    });
    if on {
        // Đã có máy vào được thì phần chỉ dẫn không còn cần đứng trước.
        asking(ui, &view);
        if view.reached || !view.near.is_empty() {
            devices(ui, &view);
            nearby(shared, ui, values, &view);
            apart(ui, &view);
            help(ui, &view);
        } else {
            help(ui, &view);
            apart(ui, &view);
            devices(ui, &view);
            nearby(shared, ui, values, &view);
        }
    }
    // Trạng thái đổi ở luồng nền.
    ui.ctx().request_repaint_after(Duration::from_secs(1));
}

fn switches(shared: &Shared, ui: &mut Ui, values: &Values, view: &View) {
    let mut on = values.bool(settings::ON);
    let address = view.addresses.get(view.chosen);
    let hint = match (on, view.door, address) {
        (false, ..) => t("Cổng chỉ mở khi bạn bật mục này và widget đang hiện.").to_owned(),
        (_, Door::Stuck, _) => t("Không mở được cổng kết nối").to_owned(),
        (_, Door::Open(_), None) => t("Máy tính chưa vào mạng nào").to_owned(),
        (_, Door::Open(port), Some(at)) => {
            tf("Đang mở tại {}", format!("{}:{port} · {}", at.ip, at.name))
        }
        (_, Door::Closed, _) => t("Cổng đang đóng vì không có widget nào hiện.").to_owned(),
    };
    if switch_row(ui, t("Bật chia sẻ"), &hint, &mut on) {
        shared.set_shared(ui.ctx(), ID, settings::ON, on.into());
    }
    ui.separator();
    let mut ask = values.bool(settings::ASK);
    let hint = t("Mỗi lần có máy gửi file tới, widget hỏi bạn rồi mới lưu.");
    if switch_row(ui, t("Hỏi trước khi nhận"), hint, &mut ask) {
        shared.set_shared(ui.ctx(), ID, settings::ASK, ask.into());
    }
}

fn folder(shared: &Shared, ui: &mut Ui, values: &Values) {
    let now = settings::folder(values);
    let mut picking = PICKING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Picking::Done(folder) = &*picking {
        let new = folder.to_string_lossy().into_owned();
        *picking = Picking::No;
        shared.set_shared(ui.ctx(), ID, settings::FOLDER, new.into());
    }
    let busy = matches!(*picking, Picking::Open);
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if ui.add(theme::solid_button(t("Đổi"))).clicked() {
                    *picking = Picking::Open;
                    pick(ui, now.clone());
                }
            });
            if ui.add(theme::solid_button(t("Mở"))).clicked() {
                let _ = std::fs::create_dir_all(&now);
                platform::open_folder(&now);
            }
            if !values.str(settings::FOLDER).is_empty()
                && ui.add(theme::solid_button(t("Mặc định"))).clicked()
            {
                shared.set_shared(ui.ctx(), ID, settings::FOLDER, "".into());
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                ui.label(RichText::new(t("Thư mục nhận")).color(colors().text));
                let path = now.display().to_string();
                let text = RichText::new(&path).size(12.).color(colors().muted);
                ui.add(Label::new(text).truncate());
            });
        });
    });
}

fn pick(ui: &Ui, now: PathBuf) {
    let ctx = ui.ctx().clone();
    std::thread::spawn(move || {
        // Thư mục mặc định có thể chưa được tạo.
        let start = now.ancestors().find(|p| p.is_dir()).unwrap_or(&now);
        let dialog = rfd::FileDialog::new().set_title(t("Thư mục nhận")).set_directory(start);
        let picked = dialog.pick_folder();
        let mut picking = PICKING.lock().unwrap_or_else(PoisonError::into_inner);
        *picking = picked.map_or(Picking::No, Picking::Done);
        drop(picking);
        ctx.request_repaint();
    });
}

fn devices(ui: &mut Ui, view: &View) {
    heading(ui, t("Máy đã liên kết"));
    theme::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if view.peers.is_empty() {
            let text = t(
                "Chưa có máy nào. Bấm nút mã QR trên widget rồi quét bằng camera của điện thoại.",
            );
            muted(ui, text);
        }
        for (i, peer) in view.peers.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            let state = if peer.online { t("Đang kết nối") } else { t("Đang vắng") };
            if row(ui, peer, state, t("Ngắt kết nối")) {
                hub().disconnect(peer.id);
            }
        }
    });
}

/// Một máy và nút của nó. Trả về `true` khi nút được bấm.
fn row(ui: &mut Ui, peer: &Peer, state: &str, button: &str) -> bool {
    let mut pressed = false;
    ui.push_id(peer.id, |ui| {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(26., 30.), Sense::hover());
            theme::draw_icon(ui.painter(), rect.center(), 8., face(peer.kind), colors().text);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                pressed = ui.add(theme::solid_button(button)).clicked();
                ui.label(RichText::new(state).size(12.).color(colors().muted));
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let name = RichText::new(&peer.name).color(colors().text);
                    ui.add(Label::new(name).truncate());
                });
            });
        });
    });
    pressed
}

/// Số cần so khi làm quen với một máy tính. Widget cũng hỏi câu này, nhưng nó có thể đang bị cửa sổ
/// này che mất.
fn asking(ui: &mut Ui, view: &View) {
    let guest = view.guests.iter().find(|g| g.code.is_some());
    let (title, about, code, buttons) = match (guest, &view.meet) {
        (Some(guest), _) => (
            tf("{} muốn kết nối", &guest.name),
            t("Chỉ cho phép khi máy kia hiện đúng số này"),
            guest.code.as_deref(),
            [t("Từ chối"), t("Cho phép")],
        ),
        (_, Some(meet)) if meet.code.is_none() => {
            (tf("Đang gọi {}", &meet.name), "", None, [t("Hủy"), ""])
        }
        (_, Some(meet)) if meet.sure => {
            (tf("Chờ {} cho phép", &meet.name), "", meet.code.as_deref(), [t("Hủy"), ""])
        }
        (_, Some(meet)) => (
            tf("So số với {}", &meet.name),
            t("Hai màn hình phải hiện cùng một số"),
            meet.code.as_deref(),
            [t("Khác nhau"), t("Giống nhau")],
        ),
        _ => return,
    };
    ui.add_space(14.);
    theme::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.label(RichText::new(title).font(theme::semibold(13.)).color(colors().text));
        if !about.is_empty() {
            muted(ui, about);
        }
        if let Some(code) = code {
            let text = RichText::new(spaced(code)).font(theme::semibold(28.));
            ui.label(text.color(colors().accent));
        }
        ui.horizontal(|ui| {
            let yes =
                !buttons[1].is_empty() && theme::primary(ui, buttons[1], colors().accent).clicked();
            let no = ui.add(theme::solid_button(buttons[0])).clicked();
            if yes || no {
                match guest {
                    Some(guest) => hub().answer(guest.id, yes),
                    None => hub().confirm(yes),
                }
            }
        });
    });
}

/// Các máy tính khác cài TomoWidget, và cách gọi thẳng khi mạng không cho chúng thấy nhau.
fn nearby(shared: &Shared, ui: &mut Ui, values: &Values, view: &View) {
    heading(ui, t("Máy tính khác"));
    theme::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let mut find = values.bool(settings::FIND);
        let hint = t("Các máy cài TomoWidget trong cùng mạng thấy tên nhau khi cùng bật chia sẻ.");
        if switch_row(ui, t("Tìm máy tính khác trong mạng"), hint, &mut find) {
            shared.set_shared(ui.ctx(), ID, settings::FIND, find.into());
        }
        // Đã có một máy tính đang nối thì nghe được hay không cũng không còn quan trọng.
        let lonely =
            find && view.near.is_empty() && !view.peers.iter().any(|p| p.direct && p.online);
        #[cfg(windows)]
        let walls = firewall::look(ui.ctx());
        #[cfg(windows)]
        if lonely && matches!(walls.hear, Wall::Unset | Wall::Blocked) {
            ui.add_space(4.);
            muted(
                ui,
                t("Tường lửa Windows chưa cho nghe các máy khác nên có thể không thấy chúng."),
            );
            // Chưa mở cả hai thì phần chỉ dẫn đã có nút này.
            if walls.enter == Wall::Open || view.reached {
                ui.add_space(4.);
                if theme::primary(ui, t("Cho phép"), colors().accent).clicked() {
                    firewall::ask();
                }
            }
        }
        for near in &view.near {
            ui.separator();
            if row(ui, near, "", t("Liên kết")) {
                hub().meet(near.id);
            }
        }
        if lonely {
            ui.separator();
            muted(ui, t("Chưa thấy máy nào. Hãy bật chia sẻ trong TomoWidget ở máy kia."));
        }
        ui.separator();
        address(ui, view);
    });
}

/// Gọi tới một máy bằng địa chỉ của nó.
fn address(ui: &mut Ui, view: &View) {
    let id = Id::unique("share-address");
    let mut text: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let ready = !text.trim().is_empty() && view.meet.is_none();
            let pressed = ui
                .add_enabled_ui(ready, |ui| ui.add(theme::solid_button(t("Liên kết"))).clicked())
                .inner;
            let edit = TextEdit::singleline(&mut text).hint_text("192.168.1.8").desired_width(170.);
            let edit = ui.add(edit);
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ready && (pressed || enter) {
                hub().meet_at(&text);
                text.clear();
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                ui.label(RichText::new(t("Địa chỉ của máy kia")).color(colors().text));
                if let (Door::Open(port), Some(at)) = (view.door, view.addresses.get(view.chosen)) {
                    let own =
                        if port == PORT { at.ip.to_string() } else { format!("{}:{port}", at.ip) };
                    let own = RichText::new(tf("Địa chỉ máy này là {}", own));
                    ui.add(Label::new(own.size(12.).color(colors().muted)).truncate());
                }
            });
        });
    });
    ui.data_mut(|d| d.insert_temp(id, text));
}

/// Hai đường dùng khi các máy không chung mạng.
fn apart(ui: &mut Ui, view: &View) {
    heading(ui, t("Khi không cùng Wi-Fi"));
    hub().look_for_tool();
    // Cổng đang đóng thì không có gì để mở đường tới.
    let ready = matches!(view.door, Door::Open(_));
    theme::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        way(ui, view, Way::Far, ready);
        let gate = view.ways.far;
        if view.ways.tool == Some(false) && gate != Gate::Open {
            muted(ui, t("Cần cài cloudflared, công cụ miễn phí của Cloudflare. Bấm Cài sẽ mở một cửa sổ chạy lệnh này:"));
            let command = RichText::new(tunnel::INSTALL).monospace().size(11.5);
            ui.add(Label::new(command.color(colors().text)).wrap());
        }
        muted(ui, t("File đi qua máy chủ của Cloudflare và được giải mã ở đó, nên đừng gửi thứ quá riêng tư. Cloudflare dành loại đường hầm này cho việc thử nghiệm nên có lúc không mở được. Đường hầm đóng khi bạn tắt chia sẻ, hoặc sau 30 phút không ai dùng."));
        let terms = RichText::new(t("Điều khoản của Cloudflare")).size(12.).color(colors().accent);
        if ui.link(terms.underline()).clicked() {
            platform::open_url(tunnel::TERMS);
        }
        ui.separator();
        way(ui, view, Way::Own, ready);
        if let Some(air) = view.ways.air.as_ref().filter(|_| view.ways.own == Gate::Open) {
            let text = tf("Tên mạng: {}", &air.name);
            ui.add(Label::new(RichText::new(text).size(12.).color(colors().text)));
            let text = tf("Mật khẩu: {}", &air.password);
            ui.add(Label::new(RichText::new(text).size(12.).color(colors().text)));
        }
        let text = if cfg!(windows) {
            t("Máy tính vẫn giữ Wi-Fi đang dùng, chỉ có thể ngắt một lúc khi bắt đầu. Mạng này không có Internet nên điện thoại có thể hỏi có muốn ở lại không, hãy chọn có.")
        } else {
            t("Nếu máy tính chỉ có một card Wi-Fi thì nó rời mạng đang dùng trong lúc phát, xong sẽ tự vào lại.")
        };
        muted(ui, text);
    });
}

/// Tên, tình trạng và nút của một đường.
fn way(ui: &mut Ui, view: &View, way: Way, ready: bool) {
    let ways = &view.ways;
    let gate = ways.gate(way);
    let bare = way == Way::Far && ways.tool == Some(false);
    let state = match (gate, way) {
        (Gate::Shut, _) => String::new(),
        (Gate::Opening, _) => t("Đang mở").into(),
        (Gate::Open, Way::Far) => ways.host.clone().unwrap_or_default(),
        (Gate::Open, _) => tf("Đang phát, {} máy đã vào", ways.inside),
        (Gate::Failed(snag), _) => reason(way, snag).into(),
    };
    let button = match gate {
        Gate::Opening => t("Hủy"),
        Gate::Open => t("Đóng"),
        _ if bare => t("Cài"),
        Gate::Failed(_) => t("Thử lại"),
        Gate::Shut => t("Mở"),
    };
    ui.push_id(("way", title(way)), |ui| {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(26., 30.), Sense::hover());
            let color = if gate == Gate::Open { colors().accent } else { colors().text };
            theme::draw_icon(ui.painter(), rect.center(), 8., symbol(way), color);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let press = ui.add_enabled_ui(ready || bare, |ui| {
                    ui.add(theme::solid_button(button)).clicked()
                });
                if press.inner {
                    match gate {
                        Gate::Opening | Gate::Open => hub().close_way(way),
                        _ if bare => tunnel::install(),
                        _ => {
                            // Widget hiện luôn thẻ có mã QR của đường này.
                            hub().open_way(way);
                            hub().choose_way(way);
                        }
                    }
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.label(RichText::new(title(way)).color(colors().text));
                    if !state.is_empty() {
                        let state = RichText::new(state).size(12.).color(colors().muted);
                        ui.add(Label::new(state).truncate());
                    }
                });
            });
        });
    });
}

/// Những thứ hay chặn máy khác vào, theo thứ tự nên thử.
fn help(ui: &mut Ui, view: &View) {
    heading(ui, t("Không vào được?"));
    theme::card().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if view.reached {
            muted(ui, t("Đã có máy khác vào được, nên mạng và tường lửa đều thông."));
            ui.add_space(6.);
        }
        let name = view.addresses.get(view.chosen).map(|at| at.name.as_str());
        step(ui, 1, t("Hai máy ở cùng một mạng Wi-Fi"), false);
        body(ui, |ui| {
            let text = t("Điện thoại phải tắt dữ liệu di động và VPN. Wi-Fi khách ở quán hay công ty thường không cho các máy thấy nhau.");
            muted(ui, text);
            if let Some(name) = name.filter(|_| view.addresses.len() > 1) {
                let text = tf("Máy tính có nhiều mạng, đang dùng {}. Bấm mũi tên cạnh địa chỉ dưới mã QR để thử mạng khác.", name);
                muted(ui, &text);
            }
        });
        ui.add_space(8.);
        wall(ui, view);
        ui.add_space(8.);
        step(ui, 3, t("Quét mã mới"), false);
        body(ui, |ui| {
            muted(ui, t("Mỗi mã QR chỉ dùng được một lần, trong ba phút. Mã qua Internet dùng được mười phút."));
        });
    });
}

fn wall(ui: &mut Ui, view: &View) {
    if !cfg!(windows) {
        step(ui, 2, t("Mở cổng trong tường lửa"), false);
        let port = if let Door::Open(port) = view.door { port } else { PORT };
        body(ui, |ui| {
            muted(ui, &tf("Nếu máy tính có bật tường lửa, hãy cho phép cổng TCP {}.", port));
            muted(ui, &tf("Để các máy tính tìm thấy nhau thì cho phép thêm cổng UDP {}.", PORT));
        });
        return;
    }
    let state = firewall::look(ui.ctx()).enter;
    let open = state == Wall::Open || view.reached;
    step(ui, 2, t("Cho TomoWidget qua tường lửa Windows"), open);
    if open {
        return;
    }
    body(ui, |ui| {
        let text = match state {
            Wall::Blocked => t(
                "Tường lửa đang chặn. Bấm Cho phép rồi xác nhận với Windows. Chỉ máy trong cùng mạng mới vào được.",
            ),
            _ => t("Bấm Cho phép rồi xác nhận với Windows. Chỉ máy trong cùng mạng mới vào được."),
        };
        muted(ui, text);
        ui.add_space(4.);
        #[cfg(windows)]
        if theme::primary(ui, t("Cho phép"), colors().accent).clicked() {
            firewall::ask();
        }
    });
}

fn muted(ui: &mut Ui, text: &str) {
    ui.add(Label::new(RichText::new(text).size(12.).color(colors().muted)).wrap());
}

/// Phần chữ của một bước, thụt vào ngang với tên bước.
fn body(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.add_space(30.);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.;
            add(ui);
        });
    });
}

/// Tên một bước, có số thứ tự hoặc dấu đã xong.
pub fn step(ui: &mut Ui, number: usize, title: &str, done: bool) {
    ui.horizontal(|ui| {
        let (mark, _) = ui.allocate_exact_size(vec2(22., 22.), Sense::hover());
        let p = ui.painter();
        let accent = colors().accent;
        let (fill, color) = if done {
            (accent, theme::contrast(accent))
        } else {
            (colors().selected, colors().text)
        };
        p.circle(mark.center(), 10., fill, theme::hairline());
        if done {
            theme::draw_icon(p, mark.center(), 5., Icon::Check, color);
        } else {
            let (at, font) = (mark.center(), theme::semibold(11.5));
            theme::text(p, at, Align2::CENTER_CENTER, &number.to_string(), font, color);
        }
        let color = if done { colors().muted } else { colors().text };
        ui.label(RichText::new(title).font(theme::semibold(13.)).color(color));
    });
}
