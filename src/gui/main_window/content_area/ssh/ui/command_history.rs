use gpui_kit::{
    component::{ActiveTheme, v_flex},
    *,
};

use super::{
    super::{TERMINAL_FONT_FAMILY, TERMINAL_TEXT_LEFT_PADDING, TerminalFrame, TerminalView},
    terminal_render::GUTTER_WIDTH,
};

impl TerminalView {
    pub(super) fn render_command_menu(
        &self,
        frame: &TerminalFrame,
        cell_width: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.active_command_menu()?;
        let cursor = frame.cursor?;
        let colors = cx.theme().colors;
        let commands = &menu.suggestions.commands;
        let row_height = 26.;
        let line_height = self.line_height();
        let above = cursor.row as f32 * line_height;
        let below = frame.lines.len().saturating_sub(cursor.row + 1) as f32 * line_height;
        let desired = commands.len().min(6) as f32 * row_height + 4.;
        let open_below = below >= desired || below >= above;
        let available = if open_below { below } else { above };
        let visible_count = (((available - 4.) / row_height) as usize).clamp(1, 6);
        let visible_count = visible_count.min(commands.len());
        let first = menu.selected.unwrap_or(0).saturating_sub(visible_count - 1);
        let height = visible_count as f32 * row_height + 4.;
        let top = if open_below {
            above + line_height
        } else {
            (above - height).max(0.)
        };
        let terminal_width = cell_width * frame.columns as f32;
        let menu_width = terminal_width.min(px(360.));
        let left = px(GUTTER_WIDTH + TERMINAL_TEXT_LEFT_PADDING)
            + (cell_width * cursor.column as f32).min(terminal_width - menu_width);
        Some(
            v_flex()
                .id("ssh-command-history")
                .absolute()
                .left(left)
                .top(px(top))
                .w(menu_width)
                .rounded_md()
                .border_1()
                .border_color(colors.border)
                .bg(colors.popover)
                .text_color(colors.popover_foreground)
                .p(px(1.))
                .shadow_md()
                .font_family(TERMINAL_FONT_FAMILY)
                .text_sm()
                .children((first..first + visible_count).map(|index| {
                    let selected = menu.selected == Some(index);
                    let row = div()
                        .id(("ssh-command-history-item", index))
                        .flex()
                        .items_center()
                        .h(px(row_height))
                        .w_full()
                        .px_2()
                        .rounded_sm()
                        .cursor_pointer()
                        .hover(|style| style.bg(colors.muted))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(SharedString::from(commands[index].clone())),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.accept_command_history(index, cx);
                        }));
                    if selected {
                        row.bg(colors.selection)
                    } else {
                        row
                    }
                }))
                .into_any_element(),
        )
    }
}
