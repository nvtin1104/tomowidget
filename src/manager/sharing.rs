//! Phần dùng chung của các widget chia sẻ trên trang tùy chỉnh: công tắc, thư mục nhận, các máy
//! đã liên kết, và chỉ dẫn khi máy khác không vào được.

use super::{heading, switch_row};
use crate::app::Shared;
use crate::i18n::{t, tf};
use crate::platform;
use crate::theme::{self, Icon, colors};
use crate::widget::Values;
use crate::widget::share::firewall::{self, Wall};
use crate::widget::share::hub::{Door, Kind, View, hub};
use crate::widget::share::settings;
use eframe::egui::{Align, Align2, Label, Layout, RichText, Sense, Ui, vec2};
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
        if view.reached {
            devices(ui, &view);
            help(ui, &view);
        } else {
            help(ui, &view);
            devices(ui, &view);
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
            ui.push_id(peer.id, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(26., 30.), Sense::hover());
                    let icon = match peer.kind {
                        Kind::Phone => Icon::Phone,
                        Kind::Tablet => Icon::Tablet,
                        Kind::Computer => Icon::Computer,
                    };
                    theme::draw_icon(ui.painter(), rect.center(), 8., icon, colors().text);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(theme::solid_button(t("Ngắt kết nối"))).clicked() {
                            hub().disconnect(peer.id);
                        }
                        let state =
                            if peer.online { t("Đang kết nối") } else { t("Đang vắng") };
                        ui.label(RichText::new(state).size(12.).color(colors().muted));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let name = RichText::new(&peer.name).color(colors().text);
                            ui.add(Label::new(name).truncate());
                        });
                    });
                });
            });
        }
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
            muted(ui, t("Mỗi mã QR chỉ dùng được một lần, trong ba phút."));
        });
    });
}

fn wall(ui: &mut Ui, view: &View) {
    if !cfg!(windows) {
        step(ui, 2, t("Mở cổng trong tường lửa"), false);
        let port = if let Door::Open(port) = view.door { port } else { 47820 };
        body(ui, |ui| {
            muted(ui, &tf("Nếu máy tính có bật tường lửa, hãy cho phép cổng TCP {}.", port));
        });
        return;
    }
    let state = firewall::look(ui.ctx());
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
