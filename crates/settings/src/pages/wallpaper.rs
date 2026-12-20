use crate::{Part, Settings, looks, system, ui};
use deskspace_core::{
    Wallpaper,
    config::{EFFECTS, EffectLook, Follow},
};
use eframe::egui::{Color32, RichText, Sense, Ui, vec2};

const KEPT_OUT: &str = "Scenes show their pictures and the most used effects, but not yet particles, text, sound or scripts.";

impl Settings {
    pub fn wallpaper(&mut self, ui: &mut Ui) {
        ui::header(ui, "Wallpaper", "One picture, video or effect across every screen, at true scale.");
        self.now_showing(ui);
        ui::choose(ui, &mut self.part, &[(Part::Gallery, "Gallery"), (Part::Adjust, "Adjust"), (Part::Turns, "Take turns")]);
        ui.add_space(6.0);
        match self.part {
            Part::Gallery => self.gallery(ui),
            Part::Adjust => self.adjust(ui),
            Part::Turns => self.turns(ui),
        }
    }

    fn now_showing(&mut self, ui: &mut Ui) {
        ui::card(ui, "", "", |ui| {
            ui.horizontal(|ui| {
                let large = ui.available_width() > 640.0;
                if ui.available_width() > 400.0 {
                    let (rect, _) = ui.allocate_exact_size(if large { vec2(272.0, 170.0) } else { vec2(192.0, 120.0) }, Sense::hover());
                    let (texture, colors) = self.showing(ui.ctx());
                    ui::picture(ui.painter(), rect, 9, texture.as_ref(), colors);
                    ui.add_space(12.0);
                }
                ui.vertical(|ui| {
                    ui.add_space(if large { 14.0 } else { 0.0 });
                    let turns = &self.config.rotation;
                    let taking = turns.on && !turns.wallpapers.is_empty();
                    ui.label(RichText::new(if taking { "Taking turns" } else { "Now showing" }).color(ui::QUIET));
                    let name = if taking { format!("{} wallpapers", turns.wallpapers.len()) } else { self.wallpaper_name(&self.config.wallpaper) };
                    ui.add_space(-4.0);
                    ui.add(eframe::egui::Label::new(RichText::new(name).font(ui::strong(19.0))).truncate());
                    ui.add_space(-4.0);
                    let kind = match self.config.wallpaper {
                        _ if taking => format!("A new one every {} minutes", turns.minutes),
                        Wallpaper::Windows => "DeskSpace leaves it alone".into(),
                        Wallpaper::Black => "Pure black, with the widgets still on".into(),
                        Wallpaper::Image { .. } => "Picture".into(),
                        Wallpaper::Video { .. } => "Video".into(),
                        Wallpaper::Effect { .. } => "Built-in effect".into(),
                        Wallpaper::Scene { .. } => "Wallpaper Engine scene".into(),
                    };
                    ui::quiet(ui, kind);
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui::button(ui, "\u{E8E5}", "Choose a file").clicked() {
                            self.add_file();
                        }
                        let ours = self.config.wallpaper != Wallpaper::Windows || taking;
                        let back = ui.add_enabled_ui(ours, |ui| ui::button(ui, "\u{E7A7}", "Use Windows' own")).inner;
                        if back.on_hover_text("Puts back what you had before DeskSpace").clicked() {
                            self.config.wallpaper = Wallpaper::Windows;
                            self.config.rotation.on = false;
                        }
                    });
                });
            });
        });
    }

    /// A picture or video of the owner's: shown, or added to those that take turns.
    fn add_file(&mut self) {
        let Some(path) = system::pick_file() else { return };
        let video = path.extension().is_some_and(|e| system::VIDEOS.contains(&e.to_string_lossy().to_lowercase().as_str()));
        self.choose_wallpaper(if video { Wallpaper::Video { path } } else { Wallpaper::Image { path } });
        self.collect_mine();
    }

    /// With turns on, this adds it to them or takes it out.
    fn choose_wallpaper(&mut self, w: Wallpaper) {
        let turns = &mut self.config.rotation;
        if !turns.on {
            self.config.wallpaper = w;
        } else if let Some(i) = turns.wallpapers.iter().position(|t| *t == w) {
            turns.wallpapers.remove(i);
        } else {
            turns.wallpapers.push(w);
        }
    }

    fn gallery(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let wide = (ui.available_width() * 0.5).clamp(220.0, 340.0);
            let icon = RichText::new("\u{E721}").font(ui::icons(13.0)).color(ui::QUIET);
            ui.add(ui::field(&mut self.search, "Search wallpapers", wide).prefix(icon).background_color(ui::CARD));
            if self.config.rotation.on {
                ui.add_space(6.0);
                ui::quiet(ui, "Click wallpapers to add them to the turns or take them out.");
            }
        });
        let wanted = self.search.trim().to_lowercase();
        let matches = |name: &str| wanted.is_empty() || name.to_lowercase().contains(&wanted);
        let mut effects: Vec<_> = EFFECTS.iter().filter(|e| matches(e)).map(|e| Wallpaper::Effect { name: e.to_string() }).collect();
        if matches("Plain black") {
            effects.push(Wallpaper::Black);
        }
        let mine: Vec<_> = self.mine.iter().filter(|w| matches(&self.wallpaper_name(w))).cloned().collect();
        let workshop: Vec<_> = self.workshop.iter().filter(|f| matches(&f.title)).map(|f| f.wallpaper.clone()).collect();
        if effects.is_empty() && mine.is_empty() && workshop.is_empty() {
            ui.add_space(12.0);
            ui::quiet(ui, format!("Nothing here is called \"{}\".", self.search.trim()));
        }
        let engine = format!("From Wallpaper Engine  ·  {}", workshop.len());
        for (title, list, least) in [("Built-in effects", effects, 150.0), ("Your files", mine, 150.0), (engine.as_str(), workshop, 150.0)] {
            if list.is_empty() {
                continue;
            }
            ui.add_space(12.0);
            ui.label(RichText::new(title).font(ui::strong(15.5)));
            ui::grid(ui, list, least, |ui, wide, w| self.wallpaper_tile(ui, wide, w));
        }
        if self.finding.is_some() {
            ui::quiet(ui, "Looking for Wallpaper Engine's wallpapers...");
        }
    }

    fn wallpaper_tile(&mut self, ui: &mut Ui, wide: f32, w: Wallpaper) {
        let turns = &self.config.rotation;
        let chosen = if turns.on { turns.wallpapers.contains(&w) } else { self.config.wallpaper == w };
        let name = self.wallpaper_name(&w);
        // Asked for only when drawn, so nothing scrolled out of view is read.
        let size = vec2(wide, (wide * 0.6).round());
        let look = if let Wallpaper::Effect { name } = &w { self.effect_look(name) } else { EffectLook::default() };
        let ctx = ui.ctx().clone();
        let r = ui::tile(ui, size, &name, chosen, |paint, rect| {
            let (texture, colors) = self.wallpaper_picture(&ctx, &format!("{w:?}"), &w, look, [320, 192]);
            ui::picture(paint, rect, 9, texture.as_ref(), colors);
            if let (None, Wallpaper::Video { .. }) = (&texture, &w) {
                let (middle, font) = (eframe::egui::Align2::CENTER_CENTER, ui::icons(22.0));
                paint.text(rect.center(), middle, "\u{E714}", font, Color32::from_white_alpha(150));
            }
        });
        if r.clicked() {
            self.choose_wallpaper(w);
        }
        if r.hovered() {
            r.on_hover_text(name);
        }
    }

    fn adjust(&mut self, ui: &mut Ui) {
        let turns = &self.config.rotation;
        let taking = turns.on && !turns.wallpapers.is_empty();
        let now: Vec<&Wallpaper> = if taking { turns.wallpapers.iter().collect() } else { vec![&self.config.wallpaper] };
        let effects: Vec<String> = now.iter().filter_map(|w| if let Wallpaper::Effect { name } = w { Some(name.clone()) } else { None }).collect();
        let framed = now.iter().any(|w| !matches!(w, Wallpaper::Windows | Wallpaper::Black | Wallpaper::Effect { .. }));
        let scene = now.iter().any(|w| matches!(w, Wallpaper::Scene { .. }));
        let moving = now.iter().any(|w| !matches!(w, Wallpaper::Windows | Wallpaper::Black | Wallpaper::Image { .. }))
            || (now.iter().any(|w| matches!(w, Wallpaper::Image { .. })) && self.config.follow != Follow::Nothing);
        let ours = now.iter().any(|w| **w != Wallpaper::Windows);
        if !effects.is_empty() {
            self.effect_options(ui, &effects);
        }
        if framed {
            ui::card(ui, "Framing", "", |ui| {
                let f = &mut self.config.framing;
                ui::row(ui, "Zoom", "", |ui| ui::slide(ui, &mut f.zoom, 1.0..=4.0, 0.01, "×"));
                ui::row(ui, "Left or right", "", |ui| ui::slide(ui, &mut f.pan_x, -1.0..=1.0, 0.01, ""));
                ui::row(ui, "Up or down", "", |ui| ui::slide(ui, &mut f.pan_y, -1.0..=1.0, 0.01, ""));
                if scene {
                    ui::quiet(ui, KEPT_OUT);
                }
            });
        }
        ui.add_enabled_ui(ours, |ui| {
            ui::card(ui, "Depth", "Follow something, and the screens look like windows into a space behind them.", |ui| self.depth(ui));
        });
        let help = "It stops on a screen with a maximized app, and everywhere on battery, where a still picture takes over.";
        ui.add_enabled_ui(moving, |ui| {
            ui::card(ui, "Motion", help, |ui| {
                ui::row(ui, "Smoothness", "More frames take more power", |ui| {
                    ui::choose(ui, &mut self.config.fps, &[(15, "15 fps"), (30, "30 fps"), (60, "60 fps")])
                });
            });
        });
        if !ours {
            ui::quiet(ui, "These need a wallpaper from the gallery. Windows' own is never changed.");
        }
    }

    fn effect_options(&mut self, ui: &mut Ui, effects: &[String]) {
        if !effects.contains(&self.tuned) {
            self.tuned = effects[0].clone();
        }
        let name = self.tuned.clone();
        let before = self.effect_look(&name);
        let mut look = before;
        ui::card(ui, &if effects.len() > 1 { "Effects".into() } else { name.clone() }, "", |ui| {
            if effects.len() > 1 {
                ui::row(ui, "Effect", "Each has options of its own", |ui| {
                    ui::pick(ui, "effect", &name, 180.0, |ui| {
                        for e in effects {
                            ui.selectable_value(&mut self.tuned, e.clone(), e);
                        }
                    });
                });
            }
            ui::row(ui, "Speed", "At 0 it stands still", |ui| ui::slide32(ui, &mut look.speed, 0.0..=3.0, 0.05, "×"));
            ui::row(ui, "Amount", "How much there is of it", |ui| ui::percent(ui, &mut look.amount, 0.0..=100.0));
            ui::line(ui);
            ui::row(ui, "Colors", "", |ui| {
                let mut own = look.colors.is_some();
                if ui::choose(ui, &mut own, &[(false, "The effect's own"), (true, "Yours")]) {
                    look.colors = own.then(|| looks::own_colors(&name));
                }
            });
            if let Some(colors) = &mut look.colors {
                ui::row(ui, "Dark, middle and bright", "", |ui| {
                    for (color, name) in colors.iter_mut().zip(["Dark", "Middle", "Bright"]) {
                        ui.name_inputs(name, |ui| ui.color_edit_button_srgb(color)).on_hover_text(name);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for (name, ready) in looks::PALETTES {
                        if ui::swatch(ui, name, ready, *colors == ready).clicked() {
                            *colors = ready;
                        }
                    }
                });
            }
            ui.add_space(4.0);
            ui.add_enabled_ui(look != EffectLook::default(), |ui| {
                if ui::button(ui, "\u{E7A7}", "Back to how it came").clicked() {
                    look = EffectLook::default();
                }
            });
        });
        if look != before {
            if look == EffectLook::default() {
                self.config.effects.remove(&name);
            } else {
                self.config.effects.insert(name, look);
            }
        }
    }

    fn depth(&mut self, ui: &mut Ui) {
        ui::row(ui, "Depth follows", "", |ui| {
            let options = [(Follow::Nothing, "Nothing"), (Follow::Mouse, "The mouse"), (Follow::Head, "My head")];
            ui::choose(ui, &mut self.config.follow, &options)
        });
        if self.config.follow == Follow::Nothing {
            return;
        }
        ui::row(ui, "Strength", "1 is what a real window would do", |ui| {
            ui::slide(ui, &mut self.config.depth, 0.0..=3.0, 0.1, "×")
        });
        if self.config.follow == Follow::Head {
            let tracker = self.config.tracker_folder();
            if !tracker.join(r"tracker\tracker.py").exists() || !tracker.join(r".venv\Scripts\python.exe").exists() {
                ui::warn(ui, format!("The head tracker isn't in {}", tracker.display()));
            }
            let help = "It is on only while the wallpaper can be seen, and its picture never leaves this PC";
            ui::row(ui, "The camera sits on", help, |ui| self.pick_monitor(ui, "camera", self.config.camera_on.clone()))
                .inspect(|key| self.config.camera_on = key.clone());
        }
    }

    /// A list of the screens. Returns the new choice when there is one; None inside it is the main screen.
    pub fn pick_monitor(&self, ui: &mut Ui, id: &str, now: Option<String>) -> Option<Option<String>> {
        let name = match &now {
            None => "Main screen",
            Some(k) => self.mons.iter().find(|m| m.key == *k).map_or("Not connected", |m| &m.name),
        };
        let mut new = now.clone();
        ui::pick(ui, id, name, 180.0, |ui| {
            ui.selectable_value(&mut new, None, "Main screen");
            for m in &self.mons {
                ui.selectable_value(&mut new, Some(m.key.clone()), &m.name);
            }
        });
        (new != now).then_some(new)
    }

    fn turns(&mut self, ui: &mut Ui) {
        ui::card(ui, "", "", |ui| {
            ui::row(ui, "Take turns", "A new wallpaper every now and then, from a list you make", |ui| {
                if ui::toggle(ui, &mut self.config.rotation.on, "Take turns").changed() && self.config.rotation.on {
                    // Starts with what is showing, so turning this on changes nothing yet.
                    let now = self.config.wallpaper.clone();
                    if self.config.rotation.wallpapers.is_empty() && now != Wallpaper::Windows {
                        self.config.rotation.wallpapers.push(now);
                    }
                }
            });
            let turns = &mut self.config.rotation;
            ui.add_enabled_ui(turns.on, |ui| {
                ui::line(ui);
                ui::row(ui, "A new one every", "", |ui| {
                    let mut own = turns.minutes as f64;
                    if ui::slide(ui, &mut own, 1.0..=240.0, 1.0, " min").changed() {
                        turns.minutes = own as u32;
                    }
                });
                ui::row(ui, "In any order", "", |ui| ui::toggle(ui, &mut turns.shuffle, "In any order"));
            });
        });
        let list = self.config.rotation.wallpapers.clone();
        ui.add_enabled_ui(self.config.rotation.on, |ui| {
            let help = if list.is_empty() { "None yet. Add some from the gallery." } else { "Click one to take it out." };
            ui::card(ui, "The list", help, |ui| {
                ui::grid(ui, list, 130.0, |ui, wide, w| self.wallpaper_tile(ui, wide, w));
                ui.horizontal(|ui| {
                    if ui::button(ui, "\u{E710}", "Add from the gallery").clicked() {
                        self.part = Part::Gallery;
                    }
                    if ui::button(ui, "\u{E8E5}", "Add a file").clicked() {
                        self.add_file();
                    }
                });
            });
        });
    }
}
