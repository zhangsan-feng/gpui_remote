use std::sync::Arc;

use gpui_kit::*;

use super::super::{TerminalCommandMenu, TerminalCommandSuggestions, TerminalView};

impl TerminalView {
    pub(in crate::gui::main_window::content_area::ssh) fn sync_command_menu(
        &mut self,
        suggestions: Option<&Arc<TerminalCommandSuggestions>>,
    ) {
        if self.command_menu.as_ref().map(|menu| &menu.suggestions) == suggestions {
            return;
        }
        if let Some(suggestions) = suggestions {
            log::debug!(
                target: "gpui_remote::terminal_pty",
                "SSH command history menu received {} candidates",
                suggestions.commands.len()
            );
        }
        self.command_menu = suggestions.cloned().map(|suggestions| TerminalCommandMenu {
            suggestions,
            selected: None,
            dismissed: false,
        });
    }

    pub(in crate::gui::main_window::content_area::ssh) fn active_command_menu(
        &self,
    ) -> Option<&TerminalCommandMenu> {
        self.command_menu.as_ref().filter(|menu| !menu.dismissed)
    }

    pub(in crate::gui::main_window::content_area::ssh) fn dismiss_command_menu(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = self.command_menu.as_mut().filter(|menu| !menu.dismissed) {
            menu.dismissed = true;
            cx.notify();
        }
    }

    pub(in crate::gui::main_window::content_area::ssh) fn handle_command_menu_key(
        &mut self,
        keystroke: &Keystroke,
        cx: &mut Context<Self>,
    ) -> bool {
        if keystroke.modifiers.modified() {
            return false;
        }
        let Some(menu) = self.command_menu.as_mut().filter(|menu| !menu.dismissed) else {
            return false;
        };
        let len = menu.suggestions.commands.len();
        match keystroke.key.as_str() {
            "up" => {
                menu.selected = Some(
                    menu.selected
                        .map_or(len - 1, |index| (index + len - 1) % len),
                )
            }
            "down" => menu.selected = Some(menu.selected.map_or(0, |index| (index + 1) % len)),
            "escape" => menu.dismissed = true,
            "enter" => {
                let selected = menu.selected;
                return selected.is_some_and(|index| self.accept_command_history(index, cx));
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn accept_command_history(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(workspace_id) = self.selected_workspace_id.as_deref() else {
            return false;
        };
        let Some(command) = self
            .active_command_menu()
            .and_then(|menu| menu.suggestions.commands.get(index))
        else {
            return false;
        };
        self.queue_input(workspace_id, Vec::new(), Some(command.clone()));
        self.dismiss_command_menu(cx);
        true
    }
}
