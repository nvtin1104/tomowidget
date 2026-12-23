//! Widget đồng hồ.

mod engine;
mod faces;
mod panels;
mod settings;

use super::{Action, Cx, Manifest, SettingGroup, Sound, Tick, Values, Widget};
use crate::theme::{self, AMBER, Icon, MUTED};
use eframe::egui::{Id, Rect, Stroke, StrokeKind, Ui, UiBuilder, Vec2, lerp, pos2, vec2};
use engine::{Engine, Now, format_left};
use panels::{Draft, Panel};
use serde_json::Value;
use settings::Look;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const DAYS: [&str; 7] = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
const PANEL_WIDTH: f32 = 292.0;
const PANEL_PAD: f32 = 14.0;

#[derive(Default)]
struct Inner {
    engine: Engine,
    draft: Draft,
}

#[derive(Default)]
pub struct Clock(Mutex<Inner>);

impl Clock {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Widget for Clock {
    fn manifest(&self) -> Manifest {
        Manifest {
            id: "clock".into(),
            name: "Đồng hồ".into(),
            version: "1.0.0".into(),
            description: "Giờ, hẹn giờ, báo thức và đếm ngược".into(),
        }
    }

    fn settings(&self) -> Vec<SettingGroup> {
        settings::groups()
    }

    fn load_state(&self, state: &Value) {
        self.lock().engine = serde_json::from_value(state.clone()).unwrap_or_default();
    }

    fn save_state(&self) -> Value {
        serde_json::to_value(&self.lock().engine).unwrap_or_default()
    }

    fn tick(&self, values: &Values) -> Tick {
        let e = &mut self.lock().engine;
        let changed = e.tick(Now::read());
        let tone = values.str("tone");
        let sound = (!e.ringing.is_empty() && tone != "off")
            .then(|| Sound { tone: tone.into(), volume: values.f32("volume") });
        Tick { changed, sound }
    }

    fn ui(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> Vec2 {
        let mut look = Look::read(cx.values);
        if cx.preview {
            look.scale = look.scale.min(1.3);
        }
        let inner = &mut *self.lock();
        let Inner { engine, draft } = inner;
        let now = Now::read();
        let s = look.scale;
        let full = ui.max_rect();
        let id = ui.scope_id();

        let status = engine.status(now);
        let ringing = !engine.ringing.is_empty() && !cx.preview;
        let alert = ringing || (!engine.missed.is_empty() && !cx.preview);
        // Mỗi lúc chỉ một màu nhấn.
        let accent = if ringing || status.is_some() { AMBER } else { look.accent };

        // Dòng chân: đang báo > đang chạy > ngày.
        let (label, value) = if ringing {
            (engine.ringing[0].label.clone(), String::new())
        } else if let Some(st) = &status {
            (st.label.clone(), format_left(st.left))
        } else if look.face == "date" {
            (faces::date_text(look.date_format, now.local), String::new())
        } else {
            (String::new(), String::new())
        };
        let has_foot = !label.is_empty();
        let label: String = if label.chars().count() > 28 {
            label.chars().take(27).chain(['…']).collect()
        } else {
            label
        };

        let p = ui.painter().clone();
        let face = faces::measure(&p, &look, now.local);
        let foot_size = 12.5 * s;
        let foot_h = if has_foot { 24.0 * s } else { 0.0 };
        let pad = vec2(20.0, 17.0) * s;
        let mut head = vec2(face.x.max(116.0 * s), face.y + foot_h) + pad * 2.0;
        if has_foot {
            head.x = head.x.max(faces::foot_width(&p, &label, &value, foot_size) + pad.x * 1.6);
        }

        let panel_id = Id::unique(("clock-panel", id));
        let height_id = Id::unique(("clock-panel-height", id));
        let mut panel: Option<Panel> = ui.data(|d| d.get_temp(panel_id)).unwrap_or_default();
        if cx.preview || alert {
            panel = None;
        }
        let expanded = panel.is_some() || alert;

        let head_rect = Rect::from_min_size(full.min, vec2(full.width(), head.y));
        let keyboard = ui.input(|i| i.focused) && ui.memory(|m| m.focused().is_some());
        let hovering = !cx.preview
            && (panel.is_some()
                || keyboard
                || ui.input(|i| i.pointer.hover_pos()).is_some_and(|m| head_rect.contains(m)));
        let t = if cx.preview {
            0.0
        } else {
            ui.ctx().animate_bool_responsive(Id::unique(("clock-hover", id)), hovering)
        };

        // Mặt đồng hồ, nhường chỗ cho hàng nút khi rê chuột.
        let icon = 25.0 * s;
        let analog = look.face == "analog";
        let rest = pos2(head_rect.center().x, head_rect.top() + pad.y + face.y / 2.0);
        let lifted_h = head.y - icon - 10.0 * s;
        let zoom = if analog { 1.0 } else { ((lifted_h - 14.0 * s) / face.y).clamp(0.55, 1.0) };
        let lifted =
            if analog { rest } else { pos2(rest.x, head_rect.top() + 3.0 * s + lifted_h / 2.0) };
        let mut fp = p.clone();
        if analog {
            fp.multiply_opacity(1.0 - 0.8 * t);
        }
        faces::paint(&fp, &look, now.local, accent, rest.lerp(lifted, t), lerp(1.0..=zoom, t));

        if has_foot && t < 1.0 {
            let mut fp = p.clone();
            fp.multiply_opacity(1.0 - t);
            let y = head_rect.bottom() - pad.y - foot_size * 0.55;
            let colors = if ringing { [AMBER, AMBER] } else { [MUTED, AMBER] };
            faces::foot(&fp, pos2(head_rect.center().x, y), &label, &value, foot_size, colors);
        }

        // Luôn dựng hàng nút, kể cả khi vô hình, để bàn phím và trình đọc màn hình tới được.
        if !cx.preview {
            let y = if analog { rest.y } else { head_rect.bottom() - 7.0 * s - icon / 2.0 };
            let step = icon + 5.0 * s;
            let running = !matches!(engine.timer, engine::Timer::Idle);
            let alarm_on = engine.alarms.iter().any(|a| a.next.is_some());
            let row = [
                (Icon::Timer, "Hẹn giờ", Some(Panel::Timer), running),
                (Icon::Alarm, "Báo thức", Some(Panel::Alarm), alarm_on),
                (Icon::Countdown, "Đếm ngược", Some(Panel::Countdown), engine.countdown.is_some()),
                (Icon::Settings, "Cài đặt", None, false),
            ];
            ui.scope(|ui| {
                ui.multiply_opacity(t);
                for (i, (kind, name, target, active)) in row.into_iter().enumerate() {
                    let x = head_rect.center().x + (i as f32 - 1.5) * step;
                    let rect = Rect::from_center_size(pos2(x, y), Vec2::splat(icon));
                    let open = target.is_some() && panel == target;
                    if open {
                        ui.painter().rect_filled(rect, 6.0, theme::white(24));
                    }
                    let color = if active || open { accent } else { MUTED };
                    if theme::icon_button(ui, rect, kind, name, color).clicked() {
                        match target {
                            Some(_) if !alert => panel = if open { None } else { target },
                            Some(_) => {}
                            None => cx.actions.push(Action::OpenSettings),
                        }
                    }
                }
            });
        }

        if let Some(st) = &status {
            let color = if st.paused { MUTED } else { AMBER };
            let y = head_rect.bottom() - 5.0;
            faces::progress(
                &p,
                head_rect.left() + 14.0,
                head_rect.right() - 14.0,
                y,
                st.fraction,
                color,
            );
        }

        let mut size = head;
        if expanded {
            let top = head_rect.bottom();
            p.hline(full.x_range(), top, theme::hairline());
            let rect = Rect::from_min_max(
                pos2(full.left() + PANEL_PAD, top + PANEL_PAD - 2.0),
                pos2(full.right() - PANEL_PAD, top + 600.0),
            );
            let out = ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| match panel {
                Some(which) => panels::show(ui, which, engine, draft, now, accent),
                None => panels::alert(ui, engine, now),
            });
            if out.inner {
                cx.actions.push(Action::StateChanged);
            }
            let h = out.response.rect.height() + PANEL_PAD * 2.0 - 2.0;
            let shown: f32 = ui.data(|d| d.get_temp(height_id)).unwrap_or(0.0);
            if (shown - h).abs() > 0.5 {
                ui.data_mut(|d| d.insert_temp(height_id, h));
                ui.ctx().request_repaint();
            }
            size = vec2(head.x.max(PANEL_WIDTH), head.y + h);
        }
        ui.data_mut(|d| d.insert_temp(panel_id, panel));

        if ringing {
            let time = ui.input(|i| i.time);
            let glow = 0.35 + 0.65 * (0.5 + 0.5 * (time * 2.6).sin() as f32);
            let stroke = Stroke::new(1.5, theme::tint(AMBER, glow));
            p.rect_stroke(full, theme::RADIUS, stroke, StrokeKind::Inside);
            ui.ctx().request_repaint_after(Duration::from_millis(33));
        } else {
            let every = if look.seconds || status.is_some() { 1_000 } else { 60_000 };
            let wait = every - now.ms.rem_euclid(every) + 5;
            ui.ctx().request_repaint_after(Duration::from_millis(wait as u64));
        }
        size
    }
}
