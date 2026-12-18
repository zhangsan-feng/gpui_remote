use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IconName, Sizable,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Enter, Escape, Textarea},
    },
    *,
};
use unicode_width::UnicodeWidthChar;

use super::super::{TERMINAL_TEXT_LEFT_PADDING, TerminalLine, TerminalView, core::SearchResults};

impl TerminalView {
    pub(super) fn render_search(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let search = self.search.as_ref()?;
        let colors = cx.theme().colors;
        let count = search.results.matches.len();
        let status = if search.query.trim().is_empty() {
            String::new()
        } else if count > 0 {
            format!("{} / {count}", search.active + 1)
        } else if search.task.is_some() {
            "搜索中…".into()
        } else {
            "无匹配".into()
        };
        Some(
            h_flex()
                .id("terminal-search")
                .on_action(
                    cx.listener(|this, _: &Escape, window, cx| this.close_search(window, cx)),
                )
                .capture_action(cx.listener(|this, enter: &Enter, _, cx| {
                    this.step_search(enter.shift, cx);
                    cx.stop_propagation();
                }))
                .w_full()
                .flex_shrink_0()
                .justify_end()
                .gap_1()
                .px_2()
                .py_1()
                .bg(colors.background)
                .border_b_1()
                .border_color(colors.border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .max_w(px(300.))
                        .child(Textarea::new(&search.input).small()),
                )
                .child(
                    div()
                        .px_2()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(status),
                )
                .child(
                    Button::new("terminal-search-previous")
                        .ghost()
                        .small()
                        .icon(IconName::ChevronUp)
                        .tooltip("上一个匹配（Shift+Enter）")
                        .disabled(count == 0)
                        .on_click(cx.listener(|this, _, _, cx| this.step_search(true, cx))),
                )
                .child(
                    Button::new("terminal-search-next")
                        .ghost()
                        .small()
                        .icon(IconName::ChevronDown)
                        .tooltip("下一个匹配（Enter）")
                        .disabled(count == 0)
                        .on_click(cx.listener(|this, _, _, cx| this.step_search(false, cx))),
                )
                .child(
                    Button::new("terminal-search-close")
                        .ghost()
                        .small()
                        .icon(IconName::Close)
                        .tooltip("关闭搜索（Esc）")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_search(window, cx);
                        })),
                ),
        )
    }
}

pub(super) fn render_search_matches(
    results: &SearchResults,
    active_match: usize,
    row: u64,
    line: &TerminalLine,
    cell_width: Pixels,
    color: Hsla,
) -> Vec<Div> {
    let matches = &results.matches;
    let first = matches
        .partition_point(|segments| segments.last().is_some_and(|segment| segment.row < row));
    let matches = matches[first..]
        .iter()
        .take_while(|segments| segments[0].row <= row);
    let mut text = None;
    let mut marks = Vec::new();
    for (offset, segments) in matches.enumerate() {
        for segment in segments.iter().filter(|segment| segment.row == row) {
            let text = text.get_or_insert_with(|| {
                line.spans
                    .iter()
                    .map(|span| span.text.as_str())
                    .collect::<String>()
            });
            let Some(prefix) = text.get(..segment.bytes.start) else {
                continue;
            };
            let Some(matched) = text.get(segment.bytes.clone()) else {
                continue;
            };
            let columns = |text: &str| {
                text.chars()
                    .map(|ch| {
                        if ch == '\t' {
                            1
                        } else {
                            ch.width().unwrap_or(0)
                        }
                    })
                    .sum::<usize>()
            };
            let active = first + offset == active_match;
            marks.push(
                div()
                    .absolute()
                    .left(px(TERMINAL_TEXT_LEFT_PADDING) + cell_width * columns(prefix) as f32)
                    .top_0()
                    .bottom_0()
                    .w(cell_width * columns(matched).max(1) as f32)
                    .bg(color.opacity(if active { 0.42 } else { 0.22 }))
                    .border_b_1()
                    .border_color(color.opacity(if active { 1.0 } else { 0.60 })),
            );
        }
    }
    marks
}
