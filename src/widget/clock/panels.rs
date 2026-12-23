//! Các khung mở rộng dưới mặt đồng hồ.

use super::engine::{Alarm, Countdown, Engine, Now, SNOOZE_MINUTES, Timer, format_left};
use super::{DAYS, faces};
use crate::theme::{self, AMBER, IVORY, Icon, MUTED};
use eframe::egui::{Align, Color32, DragValue, Layout, RichText, ScrollArea, TextEdit, Ui, vec2};
use jiff::civil::DateTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Timer,
    Alarm,
    Countdown,
}

/// Nội dung đang nhập dở.
pub struct Draft {
    timer: [i8; 3],
    alarm: (i8, i8),
    days: [bool; 7],
    label: String,
    name: String,
    /// Ngày, tháng, năm, giờ, phút.
    target: (i8, i8, i16, i8, i8),
}

impl Default for Draft {
    fn default() -> Self {
        let t = Now::read().local;
        let next = t.tomorrow().unwrap_or(t);
        Self {
            timer: [0, 10, 0],
            alarm: (7, 0),
            days: [false; 7],
            label: String::new(),
            name: String::new(),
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
        Panel::Timer => timer(ui, e, d, now, accent),
        Panel::Alarm => alarms(ui, e, d, now, accent),
        Panel::Countdown => countdown(ui, e, d, now, accent),
    }
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::semibold(13.0)).color(IVORY));
}

fn timer(ui: &mut Ui, e: &mut Engine, d: &mut Draft, now: Now, accent: Color32) -> bool {
    let mut changed = false;
    if let Some(left) = match e.timer {
        Timer::Running { end, .. } => Some(end - now.ms),
        Timer::Paused { left, .. } => Some(left),
        Timer::Idle => None,
    } {
        let paused = matches!(e.timer, Timer::Paused { .. });
        ui.horizontal(|ui| {
            let left = RichText::new(format_left(left.max(0)));
            ui.label(left.font(theme::digits("segoe", 26.0)).color(AMBER));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::icon_button_inline(ui, Icon::Reset, "Đặt lại").clicked() {
                    e.timer = Timer::Idle;
                    changed = true;
                }
                let (icon, name) = if paused {
                    (Icon::Play, "Tiếp tục")
                } else {
                    (Icon::Pause, "Tạm dừng")
                };
                if theme::icon_button_inline(ui, icon, name).clicked() {
                    e.toggle_pause(now);
                    changed = true;
                }
            });
        });
        return changed;
    }

    title(ui, "Hẹn giờ");
    ui.horizontal(|ui| {
        for minutes in [5, 15, 25, 45] {
            if theme::chip(ui, &format!("{minutes} phút"), false, accent).clicked() {
                e.start_timer(minutes * 60_000, now);
                changed = true;
            }
        }
    });
    ui.horizontal(|ui| {
        two(ui, &mut d.timer[0], 23, "Giờ");
        colon(ui);
        two(ui, &mut d.timer[1], 59, "Phút");
        colon(ui);
        two(ui, &mut d.timer[2], 59, "Giây");
        let [h, m, s] = d.timer.map(i64::from);
        let total = (h * 3600 + m * 60 + s) * 1000;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(total > 0, |ui| {
                if theme::primary(ui, "Bắt đầu", accent).clicked() {
                    e.start_timer(total, now);
                    changed = true;
                }
            });
        });
    });
    changed
}

fn day_summary(a: &Alarm) -> String {
    match a.days {
        d if d == [false; 7] => "Một lần".into(),
        d if d == [true; 7] => "Hằng ngày".into(),
        [true, true, true, true, true, false, false] => "T2 đến T6".into(),
        [false, false, false, false, false, true, true] => "Cuối tuần".into(),
        d => {
            DAYS.iter().zip(d).filter(|(_, on)| *on).map(|(n, _)| *n).collect::<Vec<_>>().join(" ")
        }
    }
}

fn alarms(ui: &mut Ui, e: &mut Engine, d: &mut Draft, now: Now, accent: Color32) -> bool {
    let mut changed = false;
    let mut remove = None;
    if e.alarms.is_empty() {
        title(ui, "Báo thức");
    }
    ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
        for (i, a) in e.alarms.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    let on = a.next.is_some();
                    let time = RichText::new(format!("{:02}:{:02}", a.hour, a.minute));
                    let color = if on { IVORY } else { MUTED };
                    ui.label(time.font(theme::digits("segoe", 19.0)).color(color));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::icon_button_inline(ui, Icon::Trash, "Xóa báo thức").clicked()
                        {
                            remove = Some(i);
                        }
                        let mut enabled = on;
                        if theme::toggle(ui, &mut enabled, &a.label, accent).changed() {
                            a.set_enabled(enabled, now);
                            changed = true;
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let text = format!("{} · {}", a.label, day_summary(a));
                            let text = RichText::new(text).size(12.0).color(MUTED);
                            ui.add(eframe::egui::Label::new(text).truncate());
                        });
                    });
                });
            });
        }
    });
    if let Some(i) = remove {
        e.alarms.remove(i);
        changed = true;
    }
    if !e.alarms.is_empty() {
        ui.separator();
    }
    ui.horizontal(|ui| {
        two(ui, &mut d.alarm.0, 23, "Giờ");
        colon(ui);
        two(ui, &mut d.alarm.1, 59, "Phút");
        ui.add(
            TextEdit::singleline(&mut d.label)
                .hint_text("Tên báo thức")
                .desired_width(f32::INFINITY),
        );
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (on, name) in d.days.iter_mut().zip(DAYS) {
            if theme::chip(ui, name, *on, accent).clicked() {
                *on = !*on;
            }
        }
    });
    ui.horizontal(|ui| {
        let hint = if d.days.contains(&true) { "Lặp hằng tuần" } else { "Báo một lần" };
        ui.label(RichText::new(hint).size(12.0).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::primary(ui, "Thêm", accent).clicked() {
                e.alarms.push(Alarm::new(d.alarm.0, d.alarm.1, d.days, &d.label, now));
                e.alarms.sort_by_key(|a| (a.hour, a.minute));
                d.label.clear();
                d.days = [false; 7];
                changed = true;
            }
        });
    });
    changed
}

fn countdown(ui: &mut Ui, e: &mut Engine, d: &mut Draft, now: Now, accent: Color32) -> bool {
    if let Some(c) = &e.countdown {
        title(ui, &c.name);
        let left = now.local.duration_until(c.target).as_millis() as i64;
        let left = RichText::new(format_left(left.max(0)));
        ui.label(left.font(theme::digits("segoe", 24.0)).color(AMBER));
        let mut cancel = false;
        ui.horizontal(|ui| {
            let when = format!(
                "{} {:02}:{:02}",
                faces::date_text("full", c.target),
                c.target.hour(),
                c.target.minute()
            );
            ui.label(RichText::new(when).size(12.0).color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                cancel = ui.button("Hủy").clicked();
            });
        });
        if cancel {
            e.countdown = None;
        }
        return cancel;
    }

    title(ui, "Đếm ngược tới sự kiện");
    ui.add(TextEdit::singleline(&mut d.name).hint_text("Tên sự kiện").desired_width(f32::INFINITY));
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
    let target = DateTime::new(*year, *month, *day, *hour, *minute, 0, 0);
    let problem = match &target {
        Err(_) => Some("Ngày này không tồn tại"),
        Ok(t) if *t <= now.local => Some("Chọn thời điểm sắp tới"),
        Ok(_) => None,
    };
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(problem.unwrap_or_default()).size(12.0).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(problem.is_none(), |ui| {
                if theme::primary(ui, "Bắt đầu", accent).clicked()
                    && let Ok(target) = target
                {
                    let name = d.name.trim();
                    let name = if name.is_empty() { "Sự kiện" } else { name };
                    e.countdown = Some(Countdown { name: name.into(), start: now.local, target });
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
            if theme::primary(ui, "Tắt", AMBER).clicked() {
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
