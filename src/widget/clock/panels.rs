//! Các khung mở rộng dưới mặt đồng hồ.

use super::engine::{Alarm, Countdown, Engine, Now, Phase, SNOOZE_MINUTES, Timer, duration_text};
use super::{DAYS, faces};
use crate::theme::{self, ACCENT, Icon, MUTED, TEXT};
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
    editing: Option<usize>,
    days: [bool; 7],
    label: String,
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
            timer: [0, 10, 0],
            alarm: (7, 0),
            editing: None,
            days: [false; 7],
            label: String::new(),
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
        Panel::Timer => timer(ui, e, d, now, accent),
        Panel::Alarm => alarms(ui, e, d, now, accent),
        Panel::Countdown => countdown(ui, e, d, now, accent),
    }
}

fn title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::semibold(13.0)).color(TEXT));
}

pub fn stopwatch(ui: &mut Ui, e: &mut Engine, now: Now, accent: Color32) -> bool {
    let watch = &mut e.stopwatch;
    let ms = watch.elapsed(now.ms);
    let running = watch.started.is_some();
    let mut changed = false;
    title(ui, "Bấm giờ");
    ui.add_space(8.);
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), 48.), eframe::egui::Sense::hover());
    faces::counter(
        ui.painter(),
        &format!(
            "{:02}:{:02}:{:02}.{:02}",
            ms / 3600000,
            ms / 60000 % 60,
            ms / 1000 % 60,
            ms / 10 % 100
        ),
        "mono",
        36.,
        rect,
        TEXT,
    );
    ui.add_space(8.);
    ui.horizontal(|ui| {
        if ui.button("Đặt lại").clicked() {
            *watch = Default::default();
            changed = true;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let name = if running {
                "Tạm dừng"
            } else if ms > 0 {
                "Tiếp tục"
            } else {
                "Bắt đầu"
            };
            if theme::primary(ui, name, accent).clicked() {
                watch.toggle(now.ms);
                changed = true;
            }
        });
    });
    if running {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    changed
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
            let (rect, _) = ui.allocate_exact_size(vec2(144., 34.), eframe::egui::Sense::hover());
            faces::counter(ui.painter(), &duration_text(left), "segoe", 26., rect, TEXT);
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
            if theme::chip(ui, &format!("{minutes} phút"), false).clicked() {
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

impl Draft {
    fn reset_alarm(&mut self) {
        self.editing = None;
        self.label.clear();
        self.days = [false; 7];
    }
    fn save_alarm(&mut self, e: &mut Engine, now: Now) {
        let mut alarm = Alarm::new(self.alarm.0, self.alarm.1, self.days, &self.label, now);
        if let Some(old) = self.editing.and_then(|i| e.alarms.get_mut(i)) {
            if old.next.is_none() {
                alarm.set_enabled(false, now);
            }
            *old = alarm;
        } else {
            e.alarms.push(alarm);
        }
        e.alarms.sort_by_key(|a| (a.hour, a.minute));
        self.reset_alarm();
    }
}

fn alarms(ui: &mut Ui, e: &mut Engine, d: &mut Draft, now: Now, accent: Color32) -> bool {
    let mut changed = false;
    let mut remove = None;
    if e.alarms.is_empty() {
        title(ui, "Báo thức mới");
    }
    ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
        for (i, a) in e.alarms.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    let on = a.next.is_some();
                    let time = RichText::new(format!("{:02}:{:02}", a.hour, a.minute));
                    let color = if on { TEXT } else { MUTED };
                    ui.label(time.font(theme::digits("segoe", 19.0)).color(color));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::icon_button_inline(ui, Icon::Trash, "Xóa báo thức").clicked()
                        {
                            remove = Some(i);
                        }
                        if ui.button("Sửa").clicked() {
                            d.editing = Some(i);
                            d.alarm = (a.hour, a.minute);
                            d.label.clone_from(&a.label);
                            d.days = a.days;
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
        if let Some(index) = d.editing {
            if i == index {
                d.reset_alarm();
            } else if i < index {
                d.editing = Some(index - 1);
            }
        }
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
            if theme::chip(ui, name, *on).clicked() {
                *on = !*on;
            }
        }
    });
    ui.horizontal(|ui| {
        let hint = if d.days.contains(&true) { "Lặp hằng tuần" } else { "Báo một lần" };
        ui.label(RichText::new(hint).size(12.0).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let editing = d.editing.is_some();
            if theme::primary(ui, if editing { "Lưu" } else { "Thêm" }, accent).clicked() {
                d.save_alarm(e, now);
                changed = true;
            }
            if editing && ui.button("Hủy").clicked() {
                d.reset_alarm();
            }
        });
    });
    changed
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
                    })
                    .size(12.)
                    .color(accent),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(if c.phase == Phase::Ready { "Xóa" } else { "Tắt" }).clicked() {
                        remove = Some(i);
                    }
                    if c.phase != Phase::Running
                        && theme::primary(
                            ui,
                            if c.phase == Phase::Ready {
                                "Bắt đầu"
                            } else {
                                "Bắt đầu lại"
                            },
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
