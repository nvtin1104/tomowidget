//! Các khung mở rộng dưới mặt đồng hồ.

use super::engine::{Countdown, Engine, Now, Phase, SNOOZE_MINUTES, duration_text};
use super::faces;
use crate::theme::{self, ACCENT, MUTED, TEXT};
use eframe::egui::{Align, Color32, DragValue, Layout, RichText, TextEdit, Ui, vec2};
use jiff::civil::DateTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Timer,
    Countdown,
}

/// Nội dung đang nhập dở.
pub struct Draft {
    name: String,
    by_date: bool,
    duration: [i8; 3],
    /// Ngày, tháng, năm, giờ, phút.
    target: (i8, i8, i16, i8, i8),
}

impl Default for Draft {
    fn default() -> Self {
        let t = Now::read().local;
        let next = t.tomorrow().unwrap_or(t);
        Self {
            name: String::new(),
            by_date: false,
            duration: [0, 5, 0],
            target: (next.day(), next.month(), next.year(), 9, 0),
        }
    }
}

fn two(ui: &mut Ui, v: &mut i8, max: i8, name: &str) {
    let r = ui.add(
        DragValue::new(v).range(0..=max).speed(0.12).custom_formatter(|n, _| format!("{n:02}")),
    );
    r.on_hover_text(name);
}

fn colon(ui: &mut Ui) {
    ui.label(RichText::new(":").color(MUTED));
}

/// Trả về `true` nếu engine vừa đổi.
pub fn show(
    ui: &mut Ui,
    panel: Panel,
    e: &mut Engine,
    d: &mut Draft,
    now: Now,
    accent: Color32,
) -> bool {
    ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
    match panel {
        Panel::Timer => false,
        Panel::Countdown => countdown(ui, e, d, now, accent),
    }
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::semibold(13.0)).color(TEXT));
}

fn countdown(ui: &mut Ui, e: &mut Engine, d: &mut Draft, now: Now, accent: Color32) -> bool {
    use eframe::egui::{Label, Sense};
    use jiff::ToSpan;
    let mut changed = false;
    let mut remove = None;
    for (i, c) in e.countdowns.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.horizontal(|ui| {
                ui.add(Label::new(RichText::new(&c.name).color(TEXT).strong()).truncate())
                    .on_hover_text(&c.name);
            });
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(138., 28.), Sense::hover());
                faces::counter(
                    ui.painter(),
                    &duration_text(c.left(now)),
                    "mono",
                    20.,
                    rect,
                    accent,
                );
                ui.label(
                    RichText::new(match c.phase {
                        Phase::Done => "Hết giờ",
                        Phase::Ready => "Đang chờ",
                        Phase::Running => "Đang chạy",
                        Phase::Paused(_) => "Tạm dừng",
                    })
                    .size(12.)
                    .color(accent),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(if c.phase == Phase::Ready { "Xóa" } else { "Tắt" }).clicked() {
                        remove = Some(i);
                    }
                    if c.phase == Phase::Running {
                        if ui.button("Tạm dừng").clicked() {
                            c.toggle_pause(now);
                            changed = true;
                        }
                    } else if matches!(c.phase, Phase::Paused(_)) {
                        if theme::primary(ui, "Tiếp tục", accent).clicked() {
                            c.toggle_pause(now);
                            changed = true;
                        }
                    } else if theme::primary(
                        ui,
                        if c.phase == Phase::Ready { "Bắt đầu" } else { "Bắt đầu lại" },
                        accent,
                    )
                    .clicked()
                    {
                        c.start_again(now);
                        changed = true;
                    }
                });
            });
            ui.separator();
        });
    }
    if let Some(i) = remove {
        e.countdowns.remove(i);
        changed = true;
    }
    if !e.countdowns.is_empty() {
        return changed;
    }
    title(ui, "Thiết lập đếm ngược");
    ui.add(
        TextEdit::singleline(&mut d.name)
            .hint_text("Nhãn, ví dụ Nghỉ giải lao")
            .desired_width(f32::INFINITY),
    );
    ui.horizontal(|ui| {
        if theme::chip(ui, "Theo thời lượng", !d.by_date).clicked() {
            d.by_date = false;
        }
        if theme::chip(ui, "Tới ngày giờ", d.by_date).clicked() {
            d.by_date = true;
        }
    });
    let target = if d.by_date {
        let (day, month, year, hour, minute) = &mut d.target;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let date = |ui: &mut Ui, v: &mut i8, max: i8, name: &str| {
                ui.add(DragValue::new(v).range(1..=max).speed(0.12)).on_hover_text(name);
            };
            date(ui, day, 31, "Ngày");
            ui.label("/");
            date(ui, month, 12, "Tháng");
            ui.label("/");
            let this_year = now.local.year();
            ui.add(DragValue::new(year).range(this_year..=this_year + 50).speed(0.05))
                .on_hover_text("Năm");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                two(ui, minute, 59, "Phút");
                colon(ui);
                two(ui, hour, 23, "Giờ");
            });
        });
        DateTime::new(*year, *month, *day, *hour, *minute, 0, 0)
    } else {
        ui.horizontal(|ui| {
            for minutes in [5, 15, 25, 45] {
                let preset = [0, minutes, 0];
                if theme::chip(ui, &format!("{minutes} phút"), d.duration == preset).clicked() {
                    d.duration = preset;
                }
            }
        });
        ui.horizontal(|ui| {
            two(ui, &mut d.duration[0], 99, "Giờ");
            ui.label("giờ");
            two(ui, &mut d.duration[1], 59, "Phút");
            ui.label("phút");
            two(ui, &mut d.duration[2], 59, "Giây");
            ui.label("giây");
        });
        let [h, m, s] = d.duration.map(i64::from);
        now.local.checked_add((h * 3600 + m * 60 + s).seconds())
    };
    let problem = match &target {
        Err(_) => Some("Ngày này không tồn tại"),
        Ok(t) if *t <= now.local => Some("Chọn thời điểm sắp tới"),
        Ok(_) => None,
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(problem.unwrap_or_default()).size(12.0).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(problem.is_none(), |ui| {
                let start = theme::primary(ui, "Bắt đầu", accent).clicked();
                let queue = !d.by_date && ui.button("Thêm vào hàng chờ").clicked();
                if (start || queue)
                    && let Ok(target) = target
                {
                    let name = if d.name.trim().is_empty() {
                        "Đếm ngược".to_owned()
                    } else {
                        d.name.trim().to_owned()
                    };
                    e.countdowns.push(Countdown {
                        name,
                        start: now.local,
                        target,
                        phase: if queue { Phase::Ready } else { Phase::Running },
                    });
                    d.name.clear();
                    changed = true;
                }
            });
        });
    });
    changed
}

/// Khung hiện khi đang kêu, hoặc khi có báo giờ đã lỡ.
pub fn alert(ui: &mut Ui, e: &mut Engine, now: Now) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        if e.ringing.is_empty() {
            let text = format!("Đã lỡ: {}", e.missed.join(", "));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Đã hiểu").clicked() {
                    e.dismiss();
                    changed = true;
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(eframe::egui::Label::new(RichText::new(text).color(MUTED)).truncate());
                });
            });
        } else {
            if theme::primary(ui, "Tắt", ACCENT).clicked() {
                e.dismiss();
                changed = true;
            }
            if ui.button(format!("Báo lại sau {SNOOZE_MINUTES} phút")).clicked() {
                e.snooze(now);
                changed = true;
            }
        }
    });
    changed
}
