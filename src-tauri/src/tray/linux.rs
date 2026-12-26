use std::sync::Mutex;
use std::thread::spawn;

use ksni::menu::{CheckmarkItem, StandardItem, Submenu};
use ksni::{Category, Handle, MenuItem, Tray, TrayMethods};
use tauri::async_runtime::{block_on, spawn as spawn_async};
use tauri::{App, AppHandle, Manager, Result};

use crate::autostart::{is_autostart_enabled, toggle_autostart};
use crate::tray::{check_updates, exit_app, reset_instance};
use crate::windows::main::{toggle_main_window, window_tray_label};

pub struct TwentyTray {
    app: AppHandle,
    label: String,
    startup_enabled: bool,
}

struct TrayHandle(Handle<TwentyTray>);

impl Tray for TwentyTray {
    fn id(&self) -> String {
        "twenty_app".to_string()
    }

    fn title(&self) -> String {
        "twenty".to_string()
    }

    fn icon_name(&self) -> String {
        "twenty_app".to_string()
    }

    fn category(&self) -> Category {
        Category::ApplicationStatus
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        toggle_window(&self.app);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: self.label.clone(),
                activate: Box::new(|tray: &mut Self, _xdg_token| {
                    toggle_window(&tray.app);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            Submenu {
                label: "Settings".into(),
                submenu: vec![
                    CheckmarkItem {
                        label: "Startup".into(),
                        checked: self.startup_enabled,
                        activate: Box::new(|tray: &mut Self, _xdg_token| {
                            toggle_startup(&tray.app);
                        }),
                        ..Default::default()
                    }
                    .into(),
                    StandardItem {
                        label: "Reset".into(),
                        activate: Box::new(|tray: &mut Self, _xdg_token| {
                            dispatch(&tray.app, |app| {
                                reset_instance(app);
                            });
                        }),
                        ..Default::default()
                    }
                    .into(),
                ],
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Update".into(),
                activate: Box::new(|tray: &mut Self, _xdg_token| {
                    dispatch(&tray.app, |app| {
                        check_updates(app);
                    });
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Exit".into(),
                activate: Box::new(|tray: &mut Self, _xdg_token| {
                    let app = tray.app.clone();

                    spawn(move || {
                        exit_app(&app);
                    });
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

pub fn setup_tray(app: &App) -> Result<()> {
    let tray = TwentyTray {
        app: app.handle().clone(),
        label: window_tray_label(app.handle()).into(),
        startup_enabled: is_autostart_enabled(app.handle()),
    };

    match block_on(tray.disable_dbus_name(true).spawn()) {
        Ok(handle) => {
            app.manage(TrayHandle(handle));
        }

        Err(error) => {
            eprintln!("Failed to spawn Linux ksni tray: {error}");
        }
    }

    Ok(())
}

pub fn sync_tray_label(app: &AppHandle) {
    dispatch(app, |app| {
        let label: String = window_tray_label(app).into();

        update_tray(app, move |tray| {
            tray.label = label;
        });
    });
}

fn toggle_window(app: &AppHandle) {
    dispatch(app, |app| {
        toggle_main_window(app);

        sync_tray_label(app);
    });
}

fn toggle_startup(app: &AppHandle) {
    let app = app.clone();

    spawn(move || {
        static LOCK: Mutex<()> = Mutex::new(());

        let Ok(_guard) = LOCK.lock() else {
            return;
        };

        if let Err(error) = toggle_autostart(&app) {
            eprintln!("Failed to toggle autostart: {error}");
        }

        let enabled = is_autostart_enabled(&app);

        update_tray(&app, move |tray| {
            tray.startup_enabled = enabled;
        });
    });
}

fn update_tray<F>(app: &AppHandle, update: F)
where
    F: FnOnce(&mut TwentyTray) + Send + 'static,
{
    let Some(state) = app.try_state::<TrayHandle>() else {
        return;
    };

    let handle = state.0.clone();

    spawn_async(async move {
        if handle.update(update).await.is_none() {
            eprintln!("Linux ksni tray is unavailable");
        }
    });
}

fn dispatch<F>(app: &AppHandle, action: F)
where
    F: FnOnce(&AppHandle) + Send + 'static,
{
    let app_handle = app.clone();

    if let Err(error) = app.run_on_main_thread(move || {
        action(&app_handle);
    }) {
        eprintln!("Failed to dispatch tray action: {error}");
    }
}
