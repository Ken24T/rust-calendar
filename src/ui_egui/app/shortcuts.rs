use super::state::ViewType;
use super::CalendarApp;
use crate::ui_egui::interface_scale;
use egui::{Key, Modifiers};

impl CalendarApp {
    pub(super) fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        // Check if we're interacting with a text input
        // This prevents view shortcuts from firing while typing
        let is_typing = ctx.wants_keyboard_input();

        if !self.show_settings_dialog {
            if let Some(percent) = interface_scale::shortcut(ctx, self.settings.ui_scale_percent) {
                let mut next = self.settings.clone();
                next.ui_scale_percent = percent;
                match self.context.settings_service().update(&next) {
                    Ok(()) => {
                        self.settings = next;
                        interface_scale::apply(ctx, percent);
                    }
                    Err(error) => self
                        .toast_manager
                        .error(format!("Cannot save interface scale. {error}")),
                }
            }
        }

        // A fast press and release can both arrive in one frame. Use the
        // modifiers attached to each key event, even if Ctrl is now up.
        let mut cancel_scale_preview = false;
        let mut cancel_theme_preview = false;
        ctx.input_mut(|i| {
            if i.key_pressed(Key::Escape) {
                if self.show_event_dialog {
                    self.show_event_dialog = false;
                    self.event_dialog_state = None;
                    self.event_dialog_date = None;
                    self.event_dialog_time = None;
                    self.event_dialog_recurrence = None;
                    self.event_to_edit = None;
                } else if self.show_settings_dialog {
                    self.state.settings_dialog_state.discard();
                    cancel_scale_preview = true;
                    self.show_ribbon = self.settings.show_ribbon;
                    self.show_settings_dialog = false;
                } else if self.state.show_search_dialog {
                    self.state.show_search_dialog = false;
                    self.state.search_dialog_state.release_results();
                } else if self.state.theme_dialog_state.is_open {
                    cancel_theme_preview = self.state.theme_dialog_state.preview_theme.is_some();
                    self.state.theme_dialog_state.close();
                } else if self.state.date_picker_state.is_open {
                    self.state.date_picker_state.close();
                } else if self.state.template_manager_state.is_open {
                    self.state.template_manager_state.close();
                }
            }

            // Skip shortcuts if user is typing in a text field
            if is_typing {
                return;
            }

            if i.consume_key(Modifiers::CTRL, Key::N) && !self.show_event_dialog {
                self.show_event_dialog = true;
                self.event_dialog_date = Some(self.current_date);
                self.event_dialog_time = None;
                self.event_dialog_recurrence = None;
                self.event_to_edit = None;
            }

            if i.consume_key(Modifiers::CTRL, Key::F) && !self.state.show_search_dialog {
                self.state.show_search_dialog = true;
            }

            if i.consume_key(Modifiers::CTRL, Key::T) {
                self.jump_to_today();
            }

            if i.consume_key(Modifiers::CTRL, Key::S) {
                self.show_settings_dialog = true;
            }

            if i.consume_key(Modifiers::CTRL, Key::B) {
                self.create_calendar_backup();
            }

            // Consume the more specific shortcut first. egui allows
            // extra Shift for a plain Ctrl shortcut.
            if i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Z)
                || i.consume_key(Modifiers::CTRL, Key::Y)
            {
                self.perform_redo();
            } else if i.consume_key(Modifiers::CTRL, Key::Z) {
                self.perform_undo();
            }

            // Ctrl+\ to toggle sidebar
            if i.consume_key(Modifiers::CTRL, Key::Backslash) {
                self.toggle_sidebar();
            }

            // View type shortcuts (only when no dialog is open)
            let any_dialog_open = self.show_event_dialog
                || self.show_settings_dialog
                || self.state.show_search_dialog
                || self.state.theme_dialog_state.is_open
                || self.state.date_picker_state.is_open
                || self.state.template_manager_state.is_open
                || self.state.show_export_range_dialog;

            if !any_dialog_open {
                // D for Day view
                if i.consume_key(Modifiers::NONE, Key::D) {
                    self.current_view = ViewType::Day;
                    self.focus_on_current_time_if_visible();
                }
                // W for Week view
                if i.consume_key(Modifiers::NONE, Key::W) {
                    self.current_view = ViewType::Week;
                    self.focus_on_current_time_if_visible();
                }
                // K for Work Week view (W is taken)
                if i.consume_key(Modifiers::NONE, Key::K) {
                    self.current_view = ViewType::WorkWeek;
                    self.focus_on_current_time_if_visible();
                }
                // M for Month view
                if i.consume_key(Modifiers::NONE, Key::M) {
                    self.current_view = ViewType::Month;
                }

                // Arrow key navigation
                if i.key_pressed(Key::ArrowLeft) {
                    self.navigate_previous();
                }
                if i.key_pressed(Key::ArrowRight) {
                    self.navigate_next();
                }

                if i.key_pressed(Key::ArrowUp) {
                    self.navigate_up();
                }
                if i.key_pressed(Key::ArrowDown) {
                    self.navigate_down();
                }
            }
        });
        if cancel_theme_preview {
            self.apply_theme_from_db(ctx);
        }
        if cancel_scale_preview {
            interface_scale::apply(ctx, self.settings.ui_scale_percent);
        }
    }
}
