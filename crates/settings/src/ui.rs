//! How the window looks: its colours, fonts, and the few controls every page is made of.

use eframe::egui::{
    self, Align, Align2, Color32, ComboBox, CornerRadius, DragValue, FontData, FontDefinitions, FontFamily, FontId, Frame,
    Galley, Layout, Painter, Rect, Response, RichText, Role, Sense, Slider, Stroke, StrokeKind, TextEdit, TextureHandle,
    Ui, Vec2, WidgetInfo, epaint::RectShape, epaint::text::VariationCoords, pos2, vec2,
};
use std::{ops::RangeInclusive, sync::Arc};

pub const PAGE: Color32 = Color32::from_rgb(17, 19, 25);
pub const SIDE: Color32 = Color32::from_rgb(12, 13, 18);
pub const CARD: Color32 = Color32::from_rgb(25, 28, 36);
pub const EDGE: Color32 = Color32::from_rgb(36, 40, 51);
const CONTROL: Color32 = Color32::from_rgb(41, 46, 59);
const HOVER: Color32 = Color32::from_rgb(52, 58, 74);
pub const TEXT: Color32 = Color32::from_rgb(234, 237, 244);
pub const QUIET: Color32 = Color32::from_rgb(156, 164, 181);
pub const WARN: Color32 = Color32::from_rgb(245, 178, 98);
/// The accent when Windows' own is nearly grey.
pub const GREEN: Color32 = Color32::from_rgb(86, 204, 164);

pub const ROUND: u8 = 12;

pub fn accent(ui: &Ui) -> Color32 {
    ui.visuals().hyperlink_color
}

/// Windows' accent colour if it is colourful enough to mark things with.
pub fn accent_from([r, g, b]: [u8; 3]) -> Color32 {
    let spread = r.max(g).max(b) - r.min(g).min(b);
    if spread < 60 { GREEN } else { Color32::from_rgb(r, g, b) }
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

/// Windows' own fonts. Where one is missing, egui's take its place.
pub fn fonts() -> FontDefinitions {
    let mut all = FontDefinitions::default();
    let windows = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("Fonts");
    let read = |names: &[&str]| names.iter().find_map(|n| std::fs::read(windows.join(n)).ok());
    let usual = all.families[&FontFamily::Proportional].clone();
    let mut add = |family: FontFamily, data: Option<FontData>| {
        let mut list = usual.clone();
        if let Some(data) = data {
            let name = format!("windows {family:?}");
            all.font_data.insert(name.clone(), Arc::new(data));
            list.insert(0, name);
        }
        all.families.insert(family, list);
    };
    let (text, heavy) = (FontFamily::Proportional, FontFamily::Name("strong".into()));
    if let Some(bytes) = read(&["SegUIVar.ttf"]) {
        // One file with every weight, kept in memory once for both.
        let data = FontData::from_static(bytes.leak());
        for (family, weight) in [(text, 400.0), (heavy, 600.0)] {
            let mut data = data.clone();
            data.tweak.coords = VariationCoords::new([("wght", weight), ("opsz", 10.5)]);
            add(family, Some(data));
        }
    } else {
        add(text, read(&["segoeui.ttf"]).map(FontData::from_owned));
        add(heavy, read(&["seguisb.ttf", "segoeuib.ttf"]).map(FontData::from_owned));
    }
    let symbols = read(&["SegoeIcons.ttf", "segmdl2.ttf"]).map(FontData::from_owned);
    add(FontFamily::Name("icons".into()), symbols);
    all
}

pub fn style(s: &mut egui::Style, accent: Color32) {
    use egui::TextStyle::*;
    let text = |size| FontId::new(size, FontFamily::Proportional);
    s.text_styles = [
        (Small, text(12.5)),
        (Body, text(14.0)),
        (Button, text(14.0)),
        (Heading, strong(26.0)),
        (Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    s.interaction.selectable_labels = false;
    s.interaction.tooltip_delay = 0.4;
    s.spacing.item_spacing = vec2(8.0, 8.0);
    s.spacing.button_padding = vec2(14.0, 6.0);
    s.spacing.interact_size = vec2(40.0, 32.0);
    s.spacing.menu_margin = 6.into();
    s.spacing.tooltip_width = 320.0;
    s.spacing.combo_height = 340.0;
    s.spacing.scroll = egui::style::ScrollStyle { bar_width: 8.0, floating_allocated_width: 0.0, ..egui::style::ScrollStyle::floating() };
    let v = &mut s.visuals;
    v.panel_fill = PAGE;
    v.window_fill = Color32::from_rgb(31, 35, 45);
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(54, 60, 76));
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(10);
    v.extreme_bg_color = Color32::from_rgb(10, 11, 15);
    v.selection.bg_fill = accent.lerp_to_gamma(CARD, 0.6);
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.hyperlink_color = accent;
    v.disabled_alpha = 0.4;
    v.numeric_color_space = egui::style::NumericColorSpace::GammaByte;
    for (w, fill, edge) in [
        (&mut v.widgets.inactive, CONTROL, Stroke::NONE),
        (&mut v.widgets.hovered, HOVER, Stroke::NONE),
        // Also what has the keyboard's focus.
        (&mut v.widgets.active, HOVER, Stroke::new(1.5, accent)),
        (&mut v.widgets.open, HOVER, Stroke::NONE),
    ] {
        w.corner_radius = CornerRadius::same(8);
        (w.bg_fill, w.weak_bg_fill) = (fill, fill);
        w.bg_stroke = edge;
        w.fg_stroke = Stroke::new(1.5, TEXT);
        w.expansion = 0.0;
    }
    v.widgets.noninteractive.fg_stroke.color = TEXT;
    v.widgets.noninteractive.bg_stroke.color = EDGE;
}

pub fn quiet(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.label(RichText::new(text).color(QUIET).size(13.0))
}

pub fn warn(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.label(RichText::new(text).color(WARN).size(13.0))
}

pub fn header(ui: &mut Ui, title: &str, text: &str) {
    ui.add_space(22.0);
    ui.label(RichText::new(title).font(strong(26.0)));
    ui.add_space(-4.0);
    ui.label(RichText::new(text).color(QUIET));
    ui.add_space(12.0);
}

/// A group of settings that belong together.
pub fn card<R>(ui: &mut Ui, title: &str, help: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = Frame::new().fill(CARD).stroke(Stroke::new(1.0, EDGE)).corner_radius(ROUND).inner_margin(egui::Margin::symmetric(18, 16));
    let inner = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.push_id(title, |ui| {
            if !title.is_empty() {
                ui.label(RichText::new(title).font(strong(15.5)));
            }
            if !help.is_empty() {
                ui.add_space(-4.0);
                quiet(ui, help);
            }
            if !(title.is_empty() && help.is_empty()) {
                ui.add_space(6.0);
            }
            add(ui)
        })
        .inner
    });
    ui.add_space(8.0);
    inner.inner
}

/// What a setting is called on the left, and its control against the right edge, or below where there is no room.
pub fn row<R>(ui: &mut Ui, name: &str, help: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.push_id(name, |ui| {
        // As wide as the controls were last time; egui has to draw them to know.
        let id = ui.scope_id().with("width");
        let known = ui.data(|d| d.get_temp::<f32>(id));
        let all = ui.available_width();
        // At first the controls get nearly everything, to see how much they want.
        let left = known.map_or(100.0, |k| all - k - 16.0);
        let below = left < 100.0;
        let left = if below { all } else { left };
        let text = |ui: &mut Ui| {
            ui.set_width(left);
            ui.spacing_mut().item_spacing.y = 1.0;
            let label = ui.label(name);
            if !help.is_empty() {
                quiet(ui, help);
            }
            label.id
        };
        let mut wide = 0.0;
        let controls = |ui: &mut Ui, label| {
            let from = ui.cursor().min.x;
            let inner = ui.label_inputs_by(label, add);
            wide = ui.min_rect().right() - from;
            inner
        };
        let inner = if below {
            let label = ui.vertical(text).inner;
            ui.horizontal(|ui| controls(ui, label))
        } else {
            ui.horizontal(|ui| {
                // The whole height at once, or the row wouldn't put the text in its middle.
                let high = |text: &str, size| ui.painter().layout(text.into(), FontId::proportional(size), TEXT, left).size().y;
                let high = high(name, 14.0) + if help.is_empty() { 0.0 } else { 1.0 + high(help, 13.0) };
                let label = ui.allocate_ui_with_layout(vec2(left, high), Layout::top_down(Align::Min), text).inner;
                ui.add_space(8.0);
                controls(ui, label)
            })
        };
        if known.is_none_or(|k| (k - wide).abs() > 0.5) {
            ui.data_mut(|d| d.insert_temp(id, wide));
            ui.ctx().request_discard("a control's width");
        }
        inner.inner
    })
    .inner
}

pub fn line(ui: &mut Ui) {
    ui.add_space(2.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, EDGE);
    ui.add_space(2.0);
}

fn focus_ring(ui: &Ui, r: &Response, rect: Rect, radius: u8) {
    if r.has_focus() {
        let stroke = Stroke::new(1.5, accent(ui));
        ui.painter().rect_stroke(rect.expand(2.5), CornerRadius::same(radius + 2), stroke, StrokeKind::Outside);
    }
}

pub fn toggle(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let (area, mut r) = ui.allocate_exact_size(vec2(42.0, 32.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, name));
    let rect = Rect::from_center_size(area.center(), vec2(42.0, 22.0));
    let how = ui.ctx().animate_bool_responsive(r.id, *on);
    let off = if r.hovered() { HOVER } else { CONTROL };
    let fill = off.lerp_to_gamma(accent(ui), how);
    ui.painter().rect_filled(rect, 11.0, fill);
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, how);
    let knob = QUIET.lerp_to_gamma(Color32::from_rgb(14, 18, 24), how);
    ui.painter().circle_filled(pos2(x, rect.center().y), if r.hovered() { 8.0 } else { 7.0 }, knob);
    focus_ring(ui, &r, rect, 11);
    r
}

/// A few choices side by side, of which one is chosen. Takes more lines where there is no room.
pub fn choose<T: PartialEq + Clone>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let pad = 13.0;
    let laid: Vec<Arc<Galley>> = options
        .iter()
        .map(|(_, name)| ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(13.5), Color32::PLACEHOLDER))
        .collect();
    let most = ui.available_width().max(120.0);
    let mut places: Vec<Vec2> = vec![];
    let (mut x, mut y, mut right) = (0.0f32, 0.0, 0.0f32);
    for galley in &laid {
        let w = galley.size().x + 2.0 * pad;
        if x > 0.0 && x + w + 6.0 > most {
            (x, y) = (0.0, y + 28.0);
        }
        places.push(vec2(x, y));
        x += w;
        right = right.max(x);
    }
    let (area, _) = ui.allocate_exact_size(vec2(right + 6.0, y + 34.0), Sense::hover());
    ui.painter().rect_filled(area, 9.0, ui.visuals().extreme_bg_color);
    let mut changed = false;
    for (i, ((option, name), galley)) in options.iter().zip(laid).enumerate() {
        let rect = Rect::from_min_size(area.min + vec2(3.0, 3.0) + places[i], vec2(galley.size().x + 2.0 * pad, 28.0));
        let r = ui.interact(rect, ui.scope_id().with(("choice", i, *name)), Sense::click());
        if r.clicked() && value != option {
            *value = option.clone();
            changed = true;
        }
        let on = value == option;
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, *name));
        let shown = ui.ctx().animate_bool_responsive(r.id, on);
        let fill = if r.hovered() { CONTROL } else { Color32::TRANSPARENT };
        ui.painter().rect_filled(rect, 7.0, fill.lerp_to_gamma(ui.visuals().selection.bg_fill, shown));
        let color = if on || r.hovered() { Color32::WHITE } else { QUIET };
        let color = if ui.is_enabled() { color } else { color.gamma_multiply(0.4) };
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
        focus_ring(ui, &r, rect.shrink(2.5), 5);
    }
    changed
}

/// A slider with its value beside it, which can also be typed.
pub fn slide(ui: &mut Ui, value: &mut f64, range: RangeInclusive<f64>, step: f64, unit: &str) -> Response {
    let places = if step >= 1.0 { 0 } else if step >= 0.1 { 1 } else { 2 };
    let wide = (ui.ctx().content_rect().width() * 0.24).clamp(150.0, 280.0);
    let before = *value;
    let r = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = wide;
            ui.spacing_mut().interact_size.y = 20.0;
            ui.add(Slider::new(value, range.clone()).show_value(false).step_by(step))
        })
        .inner;
    // Drawn over egui's own, which is larger and greyer.
    let paint = ui.painter().clone();
    paint.rect_filled(r.rect.expand(1.0), 0.0, CARD);
    let alpha = if ui.is_enabled() { 1.0 } else { 0.4 };
    let ends = r.rect.x_range().shrink(r.rect.height() / 2.5);
    let place = |v: f64| egui::remap_clamp(v, range.clone(), ends.min as f64..=ends.max as f64) as f32;
    let (y, x) = (r.rect.center().y, place(*value));
    let rail = |from: f32, to: f32, color: Color32| {
        let rect = Rect::from_min_max(pos2(from.min(to), y - 2.0), pos2(from.max(to), y + 2.0));
        paint.rect_filled(rect, 2.0, color.gamma_multiply(alpha));
    };
    rail(ends.min, ends.max, HOVER);
    // From the middle where both directions mean something.
    let zero = if *range.start() < 0.0 { place(0.0) } else { ends.min };
    rail(zero, x, accent(ui));
    let held = r.dragged() || r.hovered();
    let size = ui.ctx().animate_bool_responsive(r.id.with("held"), held);
    if r.has_focus() {
        paint.circle_stroke(pos2(x, y), 11.0, Stroke::new(1.5, accent(ui)));
    }
    paint.circle_filled(pos2(x, y), 7.0 + size, Color32::WHITE.gamma_multiply(alpha));
    paint.circle_filled(pos2(x, y), 3.5 + size * 0.5, ui.visuals().selection.bg_fill.gamma_multiply(alpha));

    let field = DragValue::new(value).range(range).speed(step).max_decimals(places).min_decimals(places).suffix(unit);
    let field = ui.add_sized(vec2(68.0, 28.0), field);
    if *value != before { r.union(field) } else { r }
}

/// The same for a setting kept as a small float.
pub fn slide32(ui: &mut Ui, value: &mut f32, range: RangeInclusive<f64>, step: f64, unit: &str) -> Response {
    // Rounded, or 0.35 would become 0.3499999940395355.
    let mut wide = (*value as f64 / step).round() * step;
    let r = slide(ui, &mut wide, range, step, unit);
    if r.changed() {
        *value = wide as f32;
    }
    r
}

/// For a setting between 0 and 1, shown in hundredths.
pub fn percent(ui: &mut Ui, value: &mut f32, range: RangeInclusive<f64>) -> Response {
    let mut hundredths = (*value as f64 * 100.0).round();
    let r = slide(ui, &mut hundredths, range, 1.0, "%");
    if r.changed() {
        *value = (hundredths / 100.0) as f32;
    }
    r
}

pub fn button(ui: &mut Ui, icon: &str, text: &str) -> Response {
    let button = if icon.is_empty() {
        egui::Button::new(text)
    } else {
        egui::Button::new((RichText::new(icon).font(icons(14.0)).color(QUIET), text))
    };
    let r = ui.add(button.min_size(vec2(0.0, 32.0)));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    r
}

/// The one thing to do here.
pub fn main_button(ui: &mut Ui, text: &str) -> Response {
    let dark = Color32::from_rgb(12, 16, 22);
    let text = RichText::new(text).font(strong(14.0)).color(dark);
    ui.add(egui::Button::new(text).fill(accent(ui)).min_size(vec2(0.0, 32.0)).wrap_mode(egui::TextWrapMode::Extend))
}

pub fn icon_button(ui: &mut Ui, icon: &str, name: &str) -> Response {
    let r = ui.add(egui::Button::new(RichText::new(icon).font(icons(14.0))).min_size(vec2(32.0, 32.0)));
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    r.on_hover_text(name)
}

/// A list that opens.
pub fn pick<R>(ui: &mut Ui, id: &str, shown: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Response {
    let arrow = |ui: &Ui, rect: Rect, _: &egui::style::WidgetVisuals, _: bool| {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "\u{E70D}", icons(10.0), QUIET);
    };
    ComboBox::from_id_salt(id).selected_text(shown).width(width).truncate().icon(arrow).show_ui(ui, add).response
}

pub fn field<'a>(text: &'a mut String, hint: &'a str, width: f32) -> TextEdit<'a> {
    TextEdit::singleline(text)
        .hint_text(RichText::new(hint).color(QUIET.gamma_multiply(0.75)))
        .desired_width(width - 20.0)
        .margin(egui::Margin::symmetric(10, 7))
}

/// Fills a box with a picture, or with a soft blend of three colours while there is none.
pub fn picture(paint: &Painter, rect: Rect, radius: impl Into<CornerRadius>, texture: Option<&TextureHandle>, colors: [[u8; 3]; 3]) {
    let radius = radius.into();
    let Some(texture) = texture else {
        return blend(paint, rect, radius, colors);
    };
    // Cut to the shape of the box, not stretched.
    let (size, all) = (texture.resolution_vec2(), pos2(0.5, 0.5));
    let k = (rect.width() / size.x).max(rect.height() / size.y);
    let uv = Rect::from_center_size(all, vec2(rect.width() / size.x / k, rect.height() / size.y / k));
    paint.add(RectShape::filled(rect, radius, Color32::WHITE).with_texture(texture.id(), uv));
}

fn blend(paint: &Painter, rect: Rect, radius: CornerRadius, colors: [[u8; 3]; 3]) {
    let [dark, middle, bright] = colors.map(|[r, g, b]| Color32::from_rgb(r, g, b));
    paint.rect_filled(rect, radius, dark);
    let mut mesh = egui::Mesh::default();
    let inner = rect.shrink(radius.nw as f32 * 0.3);
    let points = [(0.0, dark), (0.45, middle.lerp_to_gamma(dark, 0.35)), (0.78, middle), (1.0, bright.lerp_to_gamma(middle, 0.45))];
    for (i, (far, color)) in points.into_iter().enumerate() {
        let y = egui::lerp(inner.y_range(), far);
        mesh.colored_vertex(pos2(inner.left(), y), color);
        mesh.colored_vertex(pos2(inner.right(), y), color.lerp_to_gamma(dark, 0.45));
        if i > 0 {
            let n = i as u32 * 2;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    paint.add(mesh);
}

/// Something to choose by its picture, with its name below.
pub fn tile(ui: &mut Ui, size: Vec2, name: &str, chosen: bool, fill: impl FnOnce(&Painter, Rect)) -> Response {
    let (rect, r) = ui.allocate_exact_size(size + vec2(0.0, 26.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), chosen, name));
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let top = Rect::from_min_size(rect.min, size);
    let paint = ui.painter().clone();
    fill(&paint, top);
    let how = ui.ctx().animate_bool_responsive(r.id, r.hovered() || r.has_focus());
    let edge = if chosen { Stroke::new(2.5, accent(ui)) } else { Stroke::new(1.0 + how, EDGE.lerp_to_gamma(Color32::WHITE, 0.08 + 0.5 * how)) };
    paint.rect_stroke(top, 9.0, edge, StrokeKind::Inside);
    if chosen {
        let at = top.right_top() + vec2(-15.0, 15.0);
        paint.circle_filled(at, 9.0, accent(ui));
        paint.text(at, Align2::CENTER_CENTER, "\u{E73E}", icons(10.0), Color32::from_rgb(12, 16, 22));
    }
    let color = if chosen || r.hovered() { TEXT } else { QUIET };
    let font = FontId::proportional(13.0);
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(size.x - 4.0);
    let galley = paint.layout_job(job);
    paint.galley(top.left_bottom() + vec2(2.0, 5.0), galley, color);
    r
}

/// Shows as many as fit beside each other, all as wide as needed to fill the line.
pub fn grid<T>(ui: &mut Ui, items: impl IntoIterator<Item = T>, least: f32, mut add: impl FnMut(&mut Ui, f32, T)) {
    let (all, gap) = (ui.available_width(), 12.0);
    let across = (((all + gap) / (least + gap)) as usize).max(1);
    let wide = ((all - gap * (across - 1) as f32) / across as f32).floor();
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for item in items.by_ref().take(across) {
                add(ui, wide, item);
            }
        });
    }
}

/// Three colours as one small strip to choose.
pub fn swatch(ui: &mut Ui, name: &str, colors: [[u8; 3]; 3], chosen: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(58.0, 30.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), chosen, name));
    let paint = ui.painter();
    let inner = rect.shrink(3.0);
    let third = inner.width() / 3.0;
    for (i, [red, green, blue]) in colors.into_iter().enumerate() {
        let part = Rect::from_min_size(inner.min + vec2(third * i as f32, 0.0), vec2(third, inner.height()));
        let (left, right) = (if i == 0 { 6 } else { 0 }, if i == 2 { 6 } else { 0 });
        let radius = CornerRadius { nw: left, sw: left, ne: right, se: right };
        paint.rect_filled(part, radius, Color32::from_rgb(red, green, blue));
    }
    let edge = if chosen || r.has_focus() { Stroke::new(2.0, accent(ui)) } else if r.hovered() { Stroke::new(1.5, QUIET) } else { Stroke::NONE };
    paint.rect_stroke(rect, 8.0, edge, StrokeKind::Inside);
    r.on_hover_text(name)
}

/// One of several things that can each be on or off.
pub fn chip(ui: &mut Ui, text: &str, on: bool) -> Response {
    let fill = if on { ui.visuals().selection.bg_fill } else { CONTROL };
    let color = if on { Color32::WHITE } else { QUIET };
    let r = ui.add(egui::Button::new(RichText::new(text).size(13.5).color(color)).fill(fill).corner_radius(15).min_size(vec2(0.0, 30.0)));
    r.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), on, text));
    r
}

/// Keys as they look on the keyboard.
pub fn keys(ui: &mut Ui, keys: &[&str]) {
    for key in keys {
        Frame::new().fill(CONTROL).stroke(Stroke::new(1.0, HOVER)).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 3)).show(
            ui,
            |ui| ui.label(RichText::new(*key).size(12.5)),
        );
    }
}

/// A code a phone's camera reads.
pub fn qr(ui: &mut Ui, text: &str) {
    let Ok(code) = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium) else { return };
    let size = 168.0;
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("QR code for {text}")));
    let paint = ui.painter();
    paint.rect_filled(rect, 6.0, Color32::WHITE);
    // Four squares of white around it, as scanners expect.
    let one = size / (code.size() + 8) as f32;
    for y in 0..code.size() {
        for x in 0..code.size() {
            if code.get_module(x, y) {
                let at = rect.min + vec2((x + 4) as f32, (y + 4) as f32) * one;
                paint.rect_filled(egui::Rect::from_min_max(at, egui::pos2(at.x + one, at.y + one)), 0.0, Color32::BLACK);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grey_accent_gives_way_to_green() {
        assert_eq!(accent_from([128, 130, 135]), GREEN);
        assert_eq!(accent_from([90, 150, 250]), Color32::from_rgb(90, 150, 250));
    }
}
