/// Keep the saved preference intact across logins, even on an X11 desktop.
pub(super) fn compatibility_option(
    ui: &mut egui::Ui,
    preference: &mut bool,
    wayland_desktop: bool,
) -> egui::Response {
    let response = ui.add_enabled(
        wayland_desktop,
        egui::Checkbox::new(preference, "Use XWayland compatibility mode"),
    );
    if wayland_desktop {
        ui.weak("For tray hiding on Wayland, enable this option, save, then use File → Exit and reopen the app.");
        response.on_hover_text(
            "Allows tray hiding and window placement. Cinnamon can already restore positions \
             on native Wayland. Changing this option requires a restart.",
        )
    } else {
        ui.weak("You're already using X11. Compatibility mode is unnecessary.");
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compatibility_is_editable_only_on_wayland_and_preserves_the_saved_choice() {
        for wayland in [false, true] {
            for saved in [false, true] {
                let mut preference = saved;
                let ctx = egui::Context::default();
                let _ = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let checkbox = compatibility_option(ui, &mut preference, wayland);
                        assert_eq!(checkbox.enabled(), wayland);
                    });
                });
                assert_eq!(preference, saved);
            }
        }
    }
}
