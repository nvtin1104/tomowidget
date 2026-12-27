//! Trang đặt thời gian của đếm ngược, và khung hiện khi báo thức đang kêu.

use super::alarms::{WHEEL_ROW, group, wheel};
use super::engine::{Countdown, Engine, Now, Phase, SNOOZE_MINUTES};
use crate::i18n::{self, t as tr, tf};
use crate::theme::{self, colors};
use eframe::egui::{Align, Align2, DragValue, Layout, Rect, RichText, Sense, Ui, vec2};
use jiff::civil::Date;

/// Trả về `true` nếu bộ đếm vừa đổi. Chỉ sửa được khi đang chờ; mọi thay đổi hiện ngay trên widget.
pub fn countdown(ui: &mut Ui, c: &mut Countdown, now: Now) -> bool {
    let mut changed = false;
    group().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        if c.phase != Phase::Ready {
            let time = format!("{:02}:{:02}", c.target.hour(), c.target.minute());
            let status = match c.phase {
                Phase::Running if c.target.date() == now.local.date() => {
                    tf("Đang chạy, xong lúc {}", time)
                }
                Phase::Running => {
                    let date = i18n::date("full", c.target);
                    tf("Đang chạy tới {}", format!("{time} {date}"))
                }
                Phase::Done => tr("Đã hết giờ").to_owned(),
                _ => tr("Đang tạm dừng").to_owned(),
            };
            ui.label(RichText::new(status).color(colors().text));
            ui.label(
                RichText::new(tr("Bấm Đặt lại để đổi thời gian.")).size(12.5).color(colors().muted),
            );
            return;
        }
        ui.horizontal(|ui| {
            if theme::chip(ui, tr("Theo thời lượng"), !c.fixed).clicked() && c.fixed {
                c.set_duration(5 * 60, now);
                changed = true;
            }
            if theme::chip(ui, tr("Tới ngày giờ"), c.fixed).clicked() && !c.fixed {
                let day = now.local.date().tomorrow().unwrap_or(now.local.date());
                (c.start, c.target, c.fixed) = (now.local, day.at(9, 0, 0, 0), true);
                changed = true;
            }
        });
        changed |= if c.fixed { date(ui, c, now) } else { duration(ui, c, now) };
    });
    changed
}

fn duration(ui: &mut Ui, c: &mut Countdown, now: Now) -> bool {
    let seconds = c.left(now) / 1000;
    let part = |n: i64| n.min(99) as i8;
    let before = [part(seconds / 3600), part(seconds / 60 % 60), part(seconds % 60)];
    let mut parts = before;
    let size = vec2(ui.available_width(), WHEEL_ROW * 3.);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let step = (area.width() / 3.).min(116.);
    let band = Rect::from_center_size(area.center(), vec2(step * 3., WHEEL_ROW));
    ui.painter().rect_filled(band, 10., colors().selected);
    let columns =
        [(100, tr("Giờ"), tr("giờ")), (60, tr("Phút"), tr("phút")), (60, tr("Giây"), tr("giây"))];
    for (i, (value, (count, name, unit))) in parts.iter_mut().zip(columns).enumerate() {
        let center = area.center() + vec2((i as f32 - 1.) * step, 0.);
        let rect = Rect::from_center_size(center, vec2(step - 6., area.height()));
        wheel(ui, rect, value, count, name);
        let at = center + vec2(22., 3.);
        theme::text(ui.painter(), at, Align2::LEFT_CENTER, unit, theme::body(11.5), colors().muted);
    }
    ui.vertical_centered(|ui| {
        let presets = [1, 5, 10, 15, 25, 45];
        // Căn giữa: bề rộng mỗi nút gần như nhau.
        let width = presets.len() as f32 * 62. + 40.;
        ui.allocate_ui(vec2(width.min(ui.available_width()), 28.), |ui| {
            ui.horizontal_wrapped(|ui| {
                for minutes in presets {
                    let preset = [0, minutes, 0];
                    if theme::chip(ui, &tf("{} phút", minutes), before == preset).clicked() {
                        parts = preset;
                    }
                }
            });
        });
    });
    if parts == before {
        return false;
    }
    let [h, m, s] = parts.map(i64::from);
    c.set_duration(h * 3600 + m * 60 + s, now);
    true
}

fn date(ui: &mut Ui, c: &mut Countdown, now: Now) -> bool {
    let t = c.target;
    let (mut day, mut month, mut year) = (t.day(), t.month(), t.year());
    let (mut hour, mut minute) = (t.hour(), t.minute());
    let two = |n: f64, _: std::ops::RangeInclusive<usize>| format!("{n:02}");
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Ngày")).color(colors().text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let this_year = now.local.year();
            ui.add(DragValue::new(&mut year).range(this_year..=this_year + 50).speed(0.05))
                .on_hover_text(tr("Năm"));
            ui.label("/");
            ui.add(DragValue::new(&mut month).range(1..=12).speed(0.08).custom_formatter(two))
                .on_hover_text(tr("Tháng"));
            ui.label("/");
            let last = Date::new(year, month, 1).map_or(31, |d| d.days_in_month());
            day = day.min(last);
            ui.add(DragValue::new(&mut day).range(1..=last).speed(0.1).custom_formatter(two))
                .on_hover_text(tr("Ngày"));
        });
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Giờ")).color(colors().text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(DragValue::new(&mut minute).range(0..=59).speed(0.12).custom_formatter(two))
                .on_hover_text(tr("Phút"));
            ui.label(":");
            ui.add(DragValue::new(&mut hour).range(0..=23).speed(0.12).custom_formatter(two))
                .on_hover_text(tr("Giờ"));
        });
    });
    // Tháng có thể đổi sau khi ngày đã được giới hạn.
    let last = Date::new(year, month, 1).map_or(28, |d| d.days_in_month());
    if let Ok(day) = Date::new(year, month, day.min(last)) {
        c.target = day.at(hour, minute, 0, 0);
    }
    if c.target <= now.local {
        ui.label(RichText::new(tr("Chọn một thời điểm sắp tới.")).size(12.5).color(colors().muted));
    }
    c.target != t
}

/// Khung hiện khi đang kêu, hoặc khi có báo giờ đã lỡ.
pub fn alert(ui: &mut Ui, e: &mut Engine, now: Now) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        if e.ringing.is_empty() {
            let text = {
                let names: Vec<_> = e.missed.iter().map(|n| i18n::name(n)).collect();
                tf("Đã lỡ: {}", names.join(", "))
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr("Đã hiểu")).clicked() {
                    e.dismiss();
                    changed = true;
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(
                        eframe::egui::Label::new(RichText::new(text).color(colors().muted))
                            .truncate(),
                    );
                });
            });
        } else {
            if theme::primary(ui, tr("Tắt"), colors().accent).clicked() {
                e.dismiss();
                changed = true;
            }
            if ui.button(tf("Báo lại sau {} phút", SNOOZE_MINUTES)).clicked() {
                e.snooze(now);
                changed = true;
            }
        }
    });
    changed
}
