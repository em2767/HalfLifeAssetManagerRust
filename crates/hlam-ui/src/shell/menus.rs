//! Native menus (T5.3): File/Edit/View/Help with shortcuts, recent files and panel toggles.

use hlam_app::{AppState, AssetId};
use hlam_dock::{DockState, PanelId};
use rune::{MenuItem, Shortcut, Tx};

use super::{ShellState, panel_slug};

fn accel(item: MenuItem<ShellState>, chord: &str) -> MenuItem<ShellState> {
    match chord.parse::<Shortcut>() {
        Ok(shortcut) => item.key_equivalent(shortcut),
        Err(_) => item,
    }
}

pub fn build_menus(
    app: &AppState,
    dock: &DockState,
    show_controls_bar: bool,
    show_timeline: bool,
    panels_visible: bool,
) -> Vec<MenuItem<ShellState>> {
    let mut items = Vec::new();

    // File
    items.push(accel(
        MenuItem::new("Open...", |s: &mut ShellState, tx: &mut Tx| {
            super::open_file_dialog(tx);
            s.status = "Open dialog requested".to_string();
        })
        .id("file-open")
        .menu("File"),
        "mod+o",
    ));

    let mut recent_items: Vec<MenuItem<ShellState>> = Vec::new();
    for (index, path) in app.recent_files_menu().iter().enumerate() {
        let path = path.clone();
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        recent_items.push(
            MenuItem::with_action(title, move |s: &mut ShellState, _: &mut Tx| {
                s.open_path(path.clone());
            })
            .id(format!("file-recent-{index}")),
        );
    }
    if recent_items.is_empty() {
        recent_items.push(
            MenuItem::new("No Recent Files", |_: &mut ShellState, _: &mut Tx| {})
                .id("file-recent-empty")
                .enabled(false),
        );
    } else {
        recent_items.push(MenuItem::separator());
        recent_items.push(
            MenuItem::new("Clear Recent Files", |s: &mut ShellState, _: &mut Tx| {
                s.app.settings.recent_files.clear();
                s.status = "Cleared recent files".to_string();
                s.refresh_menus();
            })
            .id("file-recent-clear"),
        );
    }
    items.push(
        MenuItem::submenu("Open Recent", recent_items)
            .id("file-recent-submenu")
            .menu("File"),
    );

    items.push(accel(
        MenuItem::new("Save", |s: &mut ShellState, _: &mut Tx| {
            s.save_active();
        })
        .id("file-save")
        .menu("File"),
        "mod+s",
    ));
    items.push(accel(
        MenuItem::new("Save As...", |s: &mut ShellState, tx: &mut Tx| {
            super::save_as_dialog(s, tx);
        })
        .id("file-save-as")
        .menu("File"),
        "mod+shift+s",
    ));
    items.push(MenuItem::separator().menu("File"));
    items.push(accel(
        MenuItem::new("Close", |s: &mut ShellState, _: &mut Tx| {
            s.request_close_active();
        })
        .id("file-close")
        .menu("File"),
        "mod+w",
    ));
    items.push(
        MenuItem::new("Close All", |s: &mut ShellState, _: &mut Tx| {
            s.request_close_all();
        })
        .id("file-close-all")
        .menu("File"),
    );
    items.push(MenuItem::separator().menu("File"));
    items.push(accel(
        MenuItem::new("Quit", |_: &mut ShellState, tx: &mut Tx| {
            tx.quit();
        })
        .id("file-quit")
        .menu("File"),
        "mod+q",
    ));

    // Edit
    let has_asset = app.active_id().is_some();
    let can_undo = app.active_id().is_some_and(|id| app.can_undo(id));
    let can_redo = app.active_id().is_some_and(|id| app.can_redo(id));
    let undo_title = app
        .active_id()
        .and_then(|id| app.asset(id))
        .and_then(|asset| asset.undo.undo_label())
        .map(|label| format!("Undo {label}"))
        .unwrap_or_else(|| "Undo".to_string());
    let redo_title = app
        .active_id()
        .and_then(|id| app.asset(id))
        .and_then(|asset| asset.undo.redo_label())
        .map(|label| format!("Redo {label}"))
        .unwrap_or_else(|| "Redo".to_string());
    items.push(accel(
        MenuItem::with_action(undo_title, |s: &mut ShellState, _: &mut Tx| {
            s.undo_active();
        })
        .id("edit-undo")
        .menu("Edit")
        .enabled(can_undo),
        "mod+z",
    ));
    items.push(accel(
        MenuItem::with_action(redo_title, |s: &mut ShellState, _: &mut Tx| {
            s.redo_active();
        })
        .id("edit-redo")
        .menu("Edit")
        .enabled(can_redo),
        "mod+shift+z",
    ));
    items.push(MenuItem::separator().menu("Edit"));
    items.push(
        MenuItem::new("Reset Display Flags", |s: &mut ShellState, _: &mut Tx| {
            s.reset_display_flags();
        })
        .id("edit-reset-display-flags")
        .menu("Edit")
        .enabled(has_asset),
    );

    // View
    let mut panel_items = Vec::new();
    for panel in PanelId::ALL {
        let slug = panel_slug(panel);
        panel_items.push(
            MenuItem::with_action(panel.name(), move |s: &mut ShellState, _: &mut Tx| {
                s.toggle_panel(panel);
            })
            .id(format!("view-panel-{slug}"))
            .checked(dock.is_visible(panel)),
        );
    }
    items.push(
        MenuItem::submenu("Panels", panel_items)
            .id("view-panels-submenu")
            .menu("View"),
    );
    items.push(
        MenuItem::new("Show Panels", |s: &mut ShellState, _: &mut Tx| {
            s.toggle_dock_panels();
        })
        .id("view-show-panels")
        .menu("View")
        .checked(panels_visible),
    );
    items.push(
        MenuItem::new("Reset Layout", |s: &mut ShellState, _: &mut Tx| {
            s.reset_layout();
        })
        .id("view-reset-layout")
        .menu("View"),
    );
    items.push(MenuItem::separator().menu("View"));
    items.push(
        MenuItem::new("Controls Bar", |s: &mut ShellState, _: &mut Tx| {
            s.toggle_controls_bar();
        })
        .id("view-controls-bar")
        .menu("View")
        .checked(show_controls_bar),
    );
    items.push(
        MenuItem::new("Timeline", |s: &mut ShellState, _: &mut Tx| {
            s.toggle_timeline();
        })
        .id("view-timeline")
        .menu("View")
        .checked(show_timeline),
    );
    items.push(
        MenuItem::new("Show Edit Controls", |s: &mut ShellState, _: &mut Tx| {
            s.toggle_edit_controls();
        })
        .id("view-edit-controls")
        .menu("View")
        .checked(app.show_edit_controls),
    );
    items.push(MenuItem::separator().menu("View"));
    items.push(accel(
        MenuItem::new("Fullscreen", |s: &mut ShellState, tx: &mut Tx| {
            s.toggle_fullscreen(tx);
        })
        .id("view-fullscreen")
        .menu("View")
        .checked(app.fullscreen),
        "f11",
    ));
    items.push(MenuItem::separator().menu("View"));
    items.push(accel(
        MenuItem::new("Take Screenshot...", |s: &mut ShellState, tx: &mut Tx| {
            super::editing::take_screenshot_dialog(s, tx);
        })
        .id("view-take-screenshot")
        .menu("View")
        .enabled(has_asset),
        "f10",
    ));
    items.push(
        MenuItem::new(
            "Transparent Screenshots",
            |s: &mut ShellState, _: &mut Tx| {
                s.app.settings.transparent_screenshots = !s.app.settings.transparent_screenshots;
                let _ = s.app.save_settings();
                s.status = format!(
                    "Transparent screenshots {}",
                    if s.app.settings.transparent_screenshots {
                        "On"
                    } else {
                        "Off"
                    }
                );
                s.refresh_menus();
            },
        )
        .id("view-transparent-screenshots")
        .menu("View")
        .checked(app.settings.transparent_screenshots),
    );

    // Asset (StudioModel)
    if has_asset {
        items.push(
            MenuItem::new("Previous Camera", |s: &mut ShellState, _: &mut Tx| {
                s.cycle_camera(false);
            })
            .id("asset-camera-prev")
            .menu("Asset"),
        );
        items.push(
            MenuItem::new("Next Camera", |s: &mut ShellState, _: &mut Tx| {
                s.cycle_camera(true);
            })
            .id("asset-camera-next")
            .menu("Asset"),
        );
        items.push(
            MenuItem::new("Center View", |s: &mut ShellState, _: &mut Tx| {
                s.center_camera();
            })
            .id("asset-center-view")
            .menu("Asset"),
        );
        items.push(
            MenuItem::new("Save View", |s: &mut ShellState, _: &mut Tx| {
                s.save_view();
            })
            .id("asset-save-view")
            .menu("Asset"),
        );
        items.push(
            MenuItem::new("Restore View", |s: &mut ShellState, _: &mut Tx| {
                s.restore_view();
            })
            .id("asset-restore-view")
            .menu("Asset"),
        );
        items.push(MenuItem::separator().menu("Asset"));
        items.push(
            MenuItem::new("Flip Normals", |s: &mut ShellState, _: &mut Tx| {
                s.flip_normals_active();
            })
            .id("asset-flip-normals")
            .menu("Asset"),
        );
        items.push(
            MenuItem::new("Show QC Data", |s: &mut ShellState, _: &mut Tx| {
                super::dialogs::open_qc_dialog(s);
            })
            .id("asset-qc-data")
            .menu("Asset"),
        );
        items.push(
            MenuItem::new("Export UV Mesh...", |s: &mut ShellState, _: &mut Tx| {
                super::dialogs::open_uv_dialog(s);
            })
            .id("asset-export-uv")
            .menu("Asset"),
        );
    }

    // Tools
    items.push(
        MenuItem::new("Options...", |s: &mut ShellState, _: &mut Tx| {
            super::options::open_options(s);
        })
        .id("tools-options")
        .menu("Tools"),
    );
    items.push(MenuItem::separator().menu("Tools"));
    items.push(
        MenuItem::new("Refresh", |s: &mut ShellState, _: &mut Tx| {
            s.refresh_active();
        })
        .id("tools-refresh")
        .menu("Tools")
        .enabled(has_asset),
    );
    items.push(
        MenuItem::new("Launch Crowbar", |s: &mut ShellState, _: &mut Tx| {
            super::dialogs::request_external_program(s, hlam_app::config::CROWBAR_KEY);
        })
        .id("tools-crowbar")
        .menu("Tools"),
    );
    items.push(
        MenuItem::new("Edit QC File...", |s: &mut ShellState, tx: &mut Tx| {
            super::dialogs::edit_qc_dialog(s, tx);
        })
        .id("tools-edit-qc")
        .menu("Tools"),
    );

    // Help
    items.push(
        MenuItem::new("Open Manual...", |s: &mut ShellState, _: &mut Tx| {
            s.status = "Manual: docs/manual/HalfLifeAssetManagerManual.md".to_string();
        })
        .id("help-manual")
        .menu("Help"),
    );
    items.push(
        MenuItem::new(
            "About Half-Life Asset Manager",
            |s: &mut ShellState, _: &mut Tx| {
                super::dialogs::open_about_dialog(s);
            },
        )
        .id("help-about")
        .menu("Help"),
    );

    let _: Option<AssetId> = app.active_id();
    items
}
