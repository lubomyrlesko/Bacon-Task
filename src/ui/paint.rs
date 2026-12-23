use crate::playback::State;
use eframe::egui::*;

pub const BG: Color32 = Color32::from_rgb(22, 24, 27);
pub const PANEL: Color32 = Color32::from_rgb(36, 39, 44);
pub const FIELD: Color32 = Color32::from_rgb(48, 52, 59);
pub const RULE: Color32 = Color32::from_rgb(61, 65, 73);
pub const INK: Color32 = Color32::from_rgb(241, 241, 241);
pub const DIM: Color32 = Color32::from_rgb(170, 178, 190);
pub const CORAL: Color32 = Color32::from_rgb(253, 128, 102);
pub const PEACH: Color32 = Color32::from_rgb(253, 212, 164);
pub const MINT: Color32 = Color32::from_rgb(93, 220, 165);

pub fn theme(ctx: &Context) {
    ctx.set_theme(Theme::Dark);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = vec2(8., 8.);
        s.spacing.interact_size.y = 28.;
        s.spacing.button_padding = vec2(10., 5.);
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = BG;
        v.widgets.noninteractive.fg_stroke.color = INK;
        v.widgets.inactive.fg_stroke.color = INK;
        v.widgets.inactive.weak_bg_fill = FIELD;
        v.widgets.inactive.bg_fill = FIELD;
        v.widgets.hovered.weak_bg_fill = RULE;
        v.widgets.hovered.bg_stroke = Stroke::new(1., DIM);
        v.selection.bg_fill = Color32::from_rgb(125, 68, 61);
        v.selection.stroke = Stroke::new(1.5, PEACH);
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.corner_radius = 6.into();
        }
    })
}
pub fn state_color(s: State) -> Color32 {
    match s {
        State::Idle => DIM,
        State::Recording => Color32::from_rgb(255, 87, 94),
        State::Playing => MINT,
        State::Waiting => Color32::from_rgb(255, 163, 70),
        State::Paused => Color32::from_rgb(249, 217, 96),
    }
}
pub fn area(r: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(r.min + vec2(x, y), vec2(w, h))
}
pub fn label(ui: &Ui, p: Pos2, text: impl ToString, size: f32, color: Color32) {
    ui.painter().text(
        p,
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}
pub fn center(ui: &Ui, p: Pos2, text: impl ToString, size: f32, color: Color32) {
    ui.painter().text(
        p,
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}
pub fn card(ui: &Ui, r: Rect) {
    ui.painter().rect_filled(r, 12, PANEL);
    ui.painter().rect_stroke(
        r,
        12,
        Stroke::new(1., Color32::from_rgb(48, 51, 57)),
        StrokeKind::Inside,
    );
}
pub fn logo(ui: &Ui, p: Pos2) {
    for (i, c) in [CORAL, PEACH, CORAL].into_iter().enumerate() {
        let points = [(0., 8.), (10., 2.), (20., 5.), (31., -1.)]
            .map(|(x, y)| p + vec2(x, y + 12. * i as f32));
        ui.painter()
            .add(Shape::line(points.to_vec(), Stroke::new(5.4, c)));
        for pt in points {
            ui.painter().circle_filled(pt, 2.7, c);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Open,
    Save,
    Pin,
    Expand,
    Shrink,
    Settings,
    Record,
    Play,
    Pause,
    Stop,
    Flow,
    Back,
}
pub fn icon(ui: &Ui, c: Pos2, kind: Icon, color: Color32) {
    let p = ui.painter();
    let stroke = Stroke::new(1.65, color);
    let path = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|(x, y)| c + vec2(*x, *y)).collect(),
            stroke,
        ));
    };
    let square = |x, y, d| {
        p.rect_filled(
            Rect::from_center_size(c + vec2(x, y), Vec2::splat(d)),
            1,
            color,
        );
    };
    match kind {
        Icon::Record => {
            p.circle_filled(c, 6.4, color);
        }
        Icon::Play => {
            p.add(Shape::convex_polygon(
                vec![c + vec2(-5., -7.), c + vec2(7., 0.), c + vec2(-5., 7.)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Stop => square(0., 0., 12.),
        Icon::Pause => {
            for x in [-3.6, 3.6] {
                p.rect_filled(
                    Rect::from_center_size(c + vec2(x, 0.), vec2(4., 13.)),
                    1,
                    color,
                );
            }
        }
        Icon::Open => {
            path(&[
                (-8., 5.),
                (-8., -6.),
                (-2., -6.),
                (0., -4.),
                (6., -4.),
                (6., -1.),
            ]);
            path(&[(-8., 6.), (-5., -1.), (9., -1.), (6., 6.), (-8., 6.)]);
        }
        Icon::Save => {
            path(&[
                (-7., 7.),
                (-7., -7.),
                (3., -7.),
                (7., -3.),
                (7., 7.),
                (-7., 7.),
            ]);
            path(&[(-4., -7.), (-4., -2.), (3., -2.), (3., -7.)]);
            path(&[(-4., 7.), (-4., 2.), (4., 2.), (4., 7.)]);
        }
        Icon::Pin => {
            path(&[(1., -8.), (8., -1.)]);
            path(&[
                (2., -7.),
                (-3., -2.),
                (-7., -2.),
                (2., 7.),
                (2., 3.),
                (7., -2.),
            ]);
            path(&[(-2.5, 2.5), (-8., 8.)]);
        }
        Icon::Expand | Icon::Shrink => {
            for d in [1., -1.] {
                let b = if kind == Icon::Shrink { 1.5 } else { 7.5 };
                let a = 9. - b;
                path(&[(a * d, -b * d), (b * d, -b * d), (b * d, -a * d)]);
                path(&[(1.5 * d, -1.5 * d), (7.5 * d, -7.5 * d)]);
            }
        }
        Icon::Settings => {
            p.circle_stroke(c, 6., stroke);
            p.circle_stroke(c, 2., stroke);
            for i in 0..8 {
                let v = Vec2::angled(i as f32 * std::f32::consts::FRAC_PI_4);
                p.line_segment([c + v * 5.7, c + v * 8.6], Stroke::new(2.5, color));
            }
        }
        Icon::Flow => {
            for (x, y) in [(-6., -5.), (6., 0.), (-6., 5.)] {
                square(x, y, 5.)
            }
            path(&[(-6., -5.), (0., -5.), (0., 5.), (-6., 5.)]);
            path(&[(0., 0.), (6., 0.)]);
        }
        Icon::Back => {
            path(&[(0., -6.), (-6., 0.), (0., 6.)]);
            path(&[(-6., 0.), (8., 0.)]);
        }
    }
}
pub fn hit(
    ui: &Ui,
    r: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    enabled: bool,
) -> Response {
    ui.interact(
        r,
        ui.scope_id().with(id),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    )
}
pub fn tool(ui: &Ui, r: Rect, kind: Icon, tip: &str, enabled: bool, on: bool) -> bool {
    let response = hit(ui, r, format!("{kind:?}"), enabled).on_hover_text(tip);
    let hover = enabled && (response.hovered() || response.has_focus());
    if hover || on {
        ui.painter().rect_filled(
            r,
            8,
            if on {
                Color32::from_rgb(78, 48, 44)
            } else {
                FIELD
            },
        );
    }
    icon(
        ui,
        r.center(),
        kind,
        if !enabled {
            Color32::from_gray(90)
        } else if on {
            CORAL
        } else if hover {
            INK
        } else {
            DIM
        },
    );
    enabled && response.clicked()
}
pub fn time(d: std::time::Duration) -> String {
    let n = d.as_secs();
    format!("{:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
}
pub fn delay(ui: &mut Ui, d: &mut crate::sequence::Delay, min: u32) {
    use crate::sequence::{MAX_REPEAT, Unit};
    ui.add_sized(
        [64., 28.],
        DragValue::new(&mut d.value).range(min..=MAX_REPEAT),
    );
    ComboBox::from_id_salt("unit")
        .width(66.)
        .selected_text(d.unit.label())
        .show_ui(ui, |ui| {
            for unit in Unit::ALL {
                ui.selectable_value(&mut d.unit, unit, unit.label());
            }
        });
}
