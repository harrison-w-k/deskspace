//! Signing in with Google: settings saved to the account, and a phone that can report from anywhere.

use crate::{Settings, later, ui};
use deskspace_core::{Config, account, config};
use eframe::egui::{self, Ui};
use std::{fs, sync::mpsc::Receiver};
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{HSTRING, w},
};

#[derive(Default)]
pub struct Account {
    pub me: Option<account::Me>,
    task: Option<Receiver<Result<Done, String>>>,
    said: String,
    looked: bool,
}

enum Done {
    Me(account::Me),
    Saved,
    Loaded(Box<Config>),
    SignedOut,
}

fn open(url: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL);
    }
}

impl Settings {
    /// Takes in what a request came back with, and asks once who is signed in.
    pub fn account_news(&mut self, ctx: &egui::Context) {
        if !self.account.looked && self.shot.is_none() && account::signed_in() {
            self.account.task = Some(later(ctx, || account::me().map(Done::Me)));
        }
        self.account.looked = true;
        let Some(done) = self.account.task.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.account.task = None;
        self.account.said.clear();
        match done {
            Ok(Done::Me(me)) => self.account.me = Some(me),
            Ok(Done::Saved) => self.account.said = "Saved to your account.".into(),
            Ok(Done::Loaded(new)) => self.use_loaded(*new),
            Ok(Done::SignedOut) => self.account.me = None,
            Err(e) => {
                if !account::signed_in() {
                    self.account.me = None;
                }
                self.account.said = e;
            }
        }
    }

    /// What was here before is kept beside the settings, in case loading was a mistake.
    fn use_loaded(&mut self, new: Config) {
        let file = config::dir().join("config.json");
        if file.exists() && fs::copy(&file, file.with_extension("before-account.json")).is_err() {
            self.account.said = "Couldn't keep a copy of the settings here, so nothing was changed.".into();
            return;
        }
        let saved = self.saved.clone();
        self.take(new);
        self.saved = saved; // still what is on disk, so `save` writes the new ones
        self.save();
        self.account.said = "Loaded. The settings from before are in config.before-account.json.".into();
    }

    pub fn account_card(&mut self, ui: &mut Ui) {
        let help = "Sign in with Google to keep your settings in your own DeskSpace account and let your iPhone report from any network.";
        ui::card(ui, "Account", help, |ui| {
            let busy = self.account.task.is_some();
            let ctx = ui.ctx().clone();
            ui.add_enabled_ui(!busy, |ui| {
                if !account::signed_in() {
                    if ui::main_button(ui, "Sign in with Google").clicked() {
                        self.account.said = "Finish signing in in your browser.".into();
                        self.account.task = Some(later(&ctx, || {
                            account::sign_in(open)?;
                            account::me().map(Done::Me)
                        }));
                    }
                    return;
                }
                if let Some(me) = &self.account.me {
                    ui::quiet(ui, &format!("Signed in as {}", me.email));
                }
                ui.horizontal_wrapped(|ui| {
                    if ui::button(ui, "\u{E898}", "Save to account").on_hover_text("Replaces what was saved before").clicked() {
                        let config = self.config.clone();
                        self.account.task = Some(later(&ctx, move || account::upload(&config).map(|_| Done::Saved)));
                    }
                    if ui::button(ui, "\u{E896}", "Load from account").on_hover_text("Replaces the settings on this PC").clicked() {
                        let here = self.config.clone();
                        self.account.task = Some(later(&ctx, move || account::download(&here).map(|c| Done::Loaded(Box::new(c)))));
                    }
                    if ui::button(ui, "", "Sign out").clicked() {
                        self.account.task = Some(later(&ctx, || {
                            account::sign_out();
                            Ok(Done::SignedOut)
                        }));
                    }
                });
                ui::line(ui);
                ui::quiet(ui, "On your iPhone, scan this with the camera and sign in with the same Google account to get its address.");
                ui::qr(ui, &format!("{}/phone", account::SERVER));
            });
            if !self.account.said.is_empty() {
                ui::quiet(ui, &self.account.said);
            }
        });
    }
}
