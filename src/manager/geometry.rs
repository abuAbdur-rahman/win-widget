pub const PAD: i32 = 28;
pub const INSET: i32 = 16;
pub const GAP: i32 = 8;
pub const CONTROL: i32 = 44;
pub const BUTTON_RADIUS: i32 = CONTROL;
pub const NAV_RADIUS: i32 = 24;
pub const RADIUS: i32 = 24;
pub const ROW: i32 = 56;
pub const SCROLL_GUTTER: i32 = 16;
pub const TITLE: i32 = 28;
pub const HEADING: i32 = 16;
pub const BODY: i32 = 14;
pub const SMALL: i32 = 12;
pub const ICON: i32 = 16;
pub const SECTION: i32 = 32;
pub const EYEBROW: i32 = 24;
const CLOCK_GAP: i32 = 48;
const BRAND_TOP: i32 = 72;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Desktop,
    Layout,
    Settings,
}

impl Page {
    pub const fn slot(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(self) -> i32 {
        self.x + self.w
    }
    pub const fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub const fn with_height(self, h: i32) -> Self {
        Self { h, ..self }
    }

    pub fn inset(self, amount: i32) -> Self {
        Self::new(
            self.x + amount,
            self.y + amount,
            (self.w - 2 * amount).max(1),
            (self.h - 2 * amount).max(1),
        )
    }

    pub fn segment(self, index: i32, count: i32) -> Self {
        let available = (self.w - GAP * (count - 1)).max(count);
        let start = available * index / count;
        let end = available * (index + 1) / count;
        Self::new(self.x + start + GAP * index, self.y, end - start, self.h)
    }
}

pub struct ChoiceRow {
    pub label: Rect,
    pub choices: Rect,
    pub bounds: Rect,
}

pub struct ActionRow {
    pub bounds: Rect,
    pub title: Rect,
    pub detail: Rect,
    pub meter: Rect,
    pub action: Rect,
}

pub struct Editor {
    pub pick: Rect,
    pub arrows: Rect,
    pub undo: Rect,
    bottom: i32,
}

pub struct Frame {
    pub widget_count: i32,
    pub editing: bool,
    pub playback: bool,
    pub width: i32,
    pub height: i32,
    pub rail: i32,
    pub compact: bool,
    pub content: Rect,
    page: Page,
    has_widgets: bool,
    portable: bool,
}

pub const fn scale(value: i32, dpi: i32) -> i32 {
    value * dpi / 96
}

pub fn minimum_track(work_width: i32, work_height: i32, dpi: i32) -> (i32, i32) {
    (
        scale(488, dpi).min(work_width),
        scale(384, dpi).min(work_height),
    )
}

pub fn fit_to_work_area(window: Rect, area: Rect) -> Rect {
    let w = window.w.min(area.w);
    let h = window.h.min(area.h);
    Rect::new(
        window.x.clamp(area.x, area.right() - w),
        window.y.clamp(area.y, area.bottom() - h),
        w,
        h,
    )
}

impl Frame {
    pub fn new(width: i32, height: i32, page: Page, has_widgets: bool, portable: bool) -> Self {
        let compact = width < 728;
        let (rail, pad) = if compact { (96, INSET) } else { (184, PAD) };
        let limit = match page {
            Page::Desktop => 608,
            Page::Layout => 880,
            Page::Settings => 704,
        };
        let content = Rect::new(
            rail + pad,
            PAD,
            (width - rail - 2 * pad - SCROLL_GUTTER).clamp(1, limit),
            height - 2 * PAD,
        );
        Self {
            widget_count: 5,
            editing: false,
            playback: false,
            width,
            height,
            rail,
            compact,
            content,
            page,
            has_widgets,
            portable,
        }
    }

    pub fn nav(&self, index: i32) -> Rect {
        let top = if self.height < 240 {
            4
        } else if self.height < 300 {
            38
        } else {
            BRAND_TOP
        };
        Rect::new(
            GAP,
            top + (CONTROL + GAP) * index,
            self.rail - 2 * GAP,
            CONTROL,
        )
    }

    pub fn quit(&self) -> Rect {
        Rect::new(
            GAP,
            (self.height - CONTROL - PAD).max(self.nav(2).bottom() + GAP),
            self.rail - 2 * GAP,
            CONTROL,
        )
    }

    pub fn heading(&self) -> Rect {
        Rect::new(self.content.x, PAD, self.content.w, 36)
    }

    fn section_top(&self) -> i32 {
        self.heading().bottom() + 20
    }

    fn panel_top(&self) -> i32 {
        self.section_top() + EYEBROW + 12
    }

    pub fn lock(&self) -> Rect {
        Rect::new(self.content.right() - 148, PAD, 148, CONTROL)
    }

    pub fn add_widget(&self) -> Rect {
        Rect::new(self.content.right() - 132, PAD, 132, CONTROL)
    }

    pub fn picker_choice(&self, index: usize) -> Rect {
        let row = self.widget((index / 2) as i32);
        let cell = row.segment((index % 2) as i32, 2);
        Rect::new(cell.x, cell.y + 6, cell.w, cell.h - 12)
    }

    pub fn playback_buttons(&self) -> Rect {
        let area = self.widgets();
        Rect::new(area.x, area.bottom() + GAP, area.w, CONTROL)
    }

    pub fn picker_delete(&self) -> Rect {
        let area = self.widgets();
        let top = if self.playback {
            self.playback_buttons().bottom()
        } else {
            area.bottom()
        };
        Rect::new(area.x, top + GAP, 144, CONTROL)
    }

    pub fn widgets_heading(&self) -> Rect {
        Rect::new(self.content.x, self.section_top(), self.content.w, EYEBROW)
    }

    pub fn widgets(&self) -> Rect {
        Rect::new(
            self.content.x,
            self.panel_top(),
            self.content.w,
            self.widget_count * ROW + 2 * GAP,
        )
    }

    pub fn widget(&self, index: i32) -> Rect {
        let r = self.widgets();
        Rect::new(r.x + GAP, r.y + GAP + index * ROW, r.w - 2 * GAP, ROW)
    }

    pub fn layout_status(&self) -> Rect {
        Rect::new(self.content.x, self.section_top(), self.content.w, 20)
    }

    pub fn editor(&self) -> Editor {
        let left = self.content.x;
        let right = self.content.right();
        let y = self.layout_status().bottom() + INSET;
        let arrows_w = 4 * CONTROL + 3 * GAP;
        let undo = Rect::new(right - 128, y, 128, CONTROL);
        let wide = self.content.w >= 550;
        let pick_w = if wide {
            (self.content.w - arrows_w - undo.w - 2 * GAP).min(248)
        } else {
            (undo.x - left - GAP).max(1)
        };
        let pick = Rect::new(left, y, pick_w, CONTROL);
        let arrows = if wide {
            Rect::new(pick.right() + GAP, y, arrows_w, CONTROL)
        } else {
            Rect::new(
                left,
                pick.bottom() + GAP,
                arrows_w.min(self.content.w),
                CONTROL,
            )
        };
        Editor {
            pick,
            arrows,
            undo,
            bottom: arrows.bottom(),
        }
    }

    pub fn canvas(&self) -> Rect {
        if !self.has_widgets {
            return Rect::new(self.content.x, self.panel_top(), self.content.w, 128);
        }
        let y = self.editor().bottom + PAD;
        Rect::new(
            self.content.x,
            y,
            self.content.w,
            (self.height - y - CLOCK_GAP - CONTROL - PAD).clamp(156, 372),
        )
    }

    pub fn show_widgets(&self) -> Rect {
        let r = self.canvas();
        Rect::new(r.x + INSET, r.bottom() - INSET - CONTROL, 144, CONTROL)
    }

    pub fn appearance_heading(&self) -> Rect {
        Rect::new(self.content.x, self.section_top(), self.content.w, EYEBROW)
    }

    pub fn appearance(&self) -> Rect {
        Rect::new(
            self.content.x,
            self.panel_top(),
            self.content.w,
            2 * if self.content.w < 472 { 104 } else { 64 },
        )
    }

    pub fn choice_row(&self, index: i32) -> ChoiceRow {
        let stacked = self.content.w < 472;
        let r = self.appearance();
        let h = r.h / 2;
        let b = Rect::new(r.x, r.y + index * h, r.w, h);
        let inner = b.inset(INSET);
        let w = if stacked {
            inner.w
        } else {
            (inner.w / 2).min(264)
        };
        let choices = Rect::new(
            inner.right() - w,
            b.y + if stacked { 48 } else { (h - CONTROL) / 2 },
            w,
            CONTROL,
        );
        let label = Rect::new(
            inner.x,
            b.y + if stacked { 12 } else { INSET },
            if stacked {
                inner.w
            } else {
                choices.x - inner.x - GAP
            },
            36,
        );
        ChoiceRow {
            label,
            choices,
            bounds: b,
        }
    }

    pub fn opacity_slider(&self) -> Rect {
        let row = self.choice_row(1).choices;
        Rect::new(row.x, row.y + (CONTROL - 32) / 2, (row.w - 52).max(1), 32)
    }

    pub fn opacity_value(&self) -> Rect {
        let row = self.choice_row(1).choices;
        Rect::new(row.right() - 44, row.y + (CONTROL - 24) / 2, 44, 24)
    }

    pub fn update_heading(&self) -> Rect {
        Rect::new(
            self.content.x,
            self.appearance().bottom() + SECTION,
            self.content.w,
            EYEBROW,
        )
    }

    pub fn update(&self) -> ActionRow {
        let wide = self.content.w >= 532;
        let b = Rect::new(
            self.content.x,
            self.update_heading().bottom() + 12,
            self.content.w,
            if wide { 108 } else { 148 },
        );
        let inner = b.inset(INSET);
        let action_w = 196.min(inner.w);
        let action = if wide {
            Rect::new(inner.right() - action_w, b.y + 28, action_w, CONTROL)
        } else {
            Rect::new(inner.x, b.y + 92, action_w, CONTROL)
        };
        let text_w = if wide {
            action.x - inner.x - INSET
        } else {
            inner.w
        };
        ActionRow {
            bounds: b,
            title: Rect::new(inner.x, b.y + 12, text_w, 24),
            detail: Rect::new(inner.x, b.y + 36, text_w, 40),
            meter: Rect::new(inner.x, b.y + 80, text_w, 6),
            action,
        }
    }

    pub fn mcp_panel(&self) -> Rect {
        let top = if self.portable {
            self.shortcut().bounds.bottom()
        } else {
            self.update().bounds.bottom()
        };
        Rect::new(self.content.x, top + SECTION, self.content.w, 142)
    }

    pub fn mcp_buttons(&self) -> Rect {
        let panel = self.mcp_panel();
        Rect::new(
            panel.x + INSET,
            panel.bottom() - INSET - CONTROL,
            panel.w - 2 * INSET,
            CONTROL,
        )
    }

    pub fn shortcut(&self) -> ActionRow {
        let b = Rect::new(
            self.content.x,
            self.update().bounds.bottom() + SECTION,
            self.content.w,
            64,
        );
        let inner = b.inset(INSET);
        let width = 160.min((inner.w - GAP - 96).max(1));
        let title = Rect::new(inner.x, b.y + 22, inner.w - width - GAP, 24);
        ActionRow {
            bounds: b,
            title,
            detail: title.with_height(0),
            meter: title.with_height(0),
            action: Rect::new(inner.right() - width, b.y + 10, width, CONTROL),
        }
    }

    pub fn total_height(&self) -> i32 {
        let bottom = match self.page {
            Page::Desktop if self.editing => self.picker_delete().bottom(),
            Page::Desktop => self.widgets().bottom(),
            Page::Layout => self.canvas().bottom(),
            Page::Settings => self.mcp_panel().bottom(),
        };
        bottom + PAD
    }

    pub fn max_scroll(&self) -> i32 {
        (self.total_height() - self.height).max(0)
    }

    pub fn reveal(&self, scroll: i32, target: Rect) -> i32 {
        let next = if target.y < scroll {
            target.y - GAP
        } else if target.bottom() > scroll + self.height {
            target.bottom() - self.height + GAP
        } else {
            scroll
        };
        next.clamp(0, self.max_scroll())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_frame(page: Page, portable: bool) -> Frame {
        Frame::new(908, 601, page, true, portable)
    }

    #[test]
    fn compact_rail_keeps_quit_below_settings() {
        let frame = Frame::new(630, 220, Page::Settings, true, false);
        assert!(frame.quit().y >= frame.nav(2).bottom());
        assert!(frame.quit().bottom() <= frame.height);
    }

    #[test]
    fn added_widget_rows_are_reachable() {
        let mut frame = Frame::new(630, 384, Page::Desktop, true, false);
        frame.widget_count = 8;
        frame.editing = true;
        let last = frame.widget(7);
        let media = frame.picker_delete();
        assert!(last.bottom() < media.y);
        assert!(media.bottom() <= frame.height + frame.max_scroll());
    }

    #[test]
    fn content_stays_next_to_the_rail_when_maximized() {
        let normal = Frame::new(924, 640, Page::Desktop, true, false);
        let wide = Frame::new(1920, 900, Page::Desktop, true, false);
        assert_eq!(normal.content, wide.content.with_height(normal.content.h));
        assert_eq!(wide.content.x - wide.rail, PAD);
        assert!(wide.content.w <= 640);
    }

    #[test]
    fn every_button_uses_the_same_height_and_pill_radius() {
        let frame = page_frame(Page::Layout, true);
        let mut heights = vec![
            frame.nav(0).h,
            frame.nav(2).h,
            frame.lock().h,
            frame.editor().pick.h,
            frame.editor().undo.h,
            frame.canvas().h.min(CONTROL),
        ];
        let settings = page_frame(Page::Settings, true);
        heights.extend([
            settings.choice_row(0).choices.h,
            settings.choice_row(1).choices.h,
            settings.update().action.h,
            settings.shortcut().action.h,
        ]);
        assert!(heights.iter().all(|height| *height == CONTROL));
        assert_eq!(BUTTON_RADIUS, CONTROL);
        const { assert!(NAV_RADIUS < BUTTON_RADIUS) };
    }

    #[test]
    fn sections_get_a_consistent_vertical_rhythm() {
        let desktop = page_frame(Page::Desktop, false);
        assert_eq!(desktop.heading().bottom() + 20, desktop.widgets_heading().y);
        assert_eq!(desktop.widgets_heading().bottom() + 12, desktop.widgets().y);

        let layout = page_frame(Page::Layout, true);
        assert_eq!(layout.lock().y, layout.heading().y);
        assert_eq!(layout.heading().bottom() + 20, layout.layout_status().y);
        assert_eq!(
            layout.layout_status().bottom() + INSET,
            layout.editor().pick.y
        );
        assert_eq!(layout.editor().pick.bottom() + PAD, layout.canvas().y);

        let settings = page_frame(Page::Settings, true);
        assert_eq!(
            settings.heading().bottom() + 20,
            settings.appearance_heading().y
        );
        assert_eq!(
            settings.appearance_heading().bottom() + 12,
            settings.appearance().y
        );
        assert_eq!(
            settings.appearance().bottom() + SECTION,
            settings.update_heading().y
        );
        assert_eq!(
            settings.update_heading().bottom() + 12,
            settings.update().bounds.y
        );
        assert_eq!(
            settings.update().bounds.bottom() + SECTION,
            settings.shortcut().bounds.y
        );
    }

    #[test]
    fn the_opacity_slider_sits_beside_its_value() {
        for width in [460, 908] {
            let frame = Frame::new(width, 601, Page::Settings, true, false);
            let row = frame.choice_row(1).choices;
            let slider = frame.opacity_slider();
            let value = frame.opacity_value();
            assert!(slider.right() + GAP <= value.x);
            assert_eq!(value.right(), row.right());
            assert!(slider.y >= row.y && slider.bottom() <= row.bottom());
            assert_eq!(slider.h, 32);
        }
    }

    #[test]
    fn short_high_dpi_view_keeps_update_reachable() {
        assert_eq!(minimum_track(1366, 728, 192).1, 728);
        let area = Rect::new(-1366, 0, 1366, 728);
        assert_eq!(
            fit_to_work_area(Rect::new(-1000, 20, 1848, 1280), area),
            area
        );
        let frame = Frame::new(667, 326, Page::Settings, true, true);
        assert!(frame.compact);
        assert!(frame.nav(2).bottom() + GAP <= frame.quit().y);
        assert!(frame.max_scroll() > 0);
        let button = frame.update().action;
        let offset = frame.reveal(0, button);
        assert!(button.y >= offset && button.bottom() <= offset + frame.height);
        let shortcut = frame.shortcut().action;
        assert!(shortcut.bottom() <= frame.height + frame.reveal(offset, shortcut));
    }

    #[test]
    fn normal_layout_does_not_scroll_for_bottom_padding_alone() {
        let frame = Frame::new(908, 601, Page::Layout, true, true);
        assert_eq!(frame.max_scroll(), 0);
    }

    #[test]
    fn clickable_rows_keep_clear_of_their_panels_rounded_corners() {
        let frame = Frame::new(908, 601, Page::Desktop, true, true);
        assert_eq!(frame.widget(0).x - frame.widgets().x, GAP);
        assert_eq!(frame.widgets().bottom() - frame.widget(4).bottom(), GAP);
    }

    #[test]
    fn narrow_settings_stack_controls_without_horizontal_overflow() {
        let frame = Frame::new(460, 372, Page::Settings, true, false);
        let theme = frame.choice_row(0);
        let opacity = frame.choice_row(1);
        assert!(theme.choices.y > theme.label.y);
        assert_eq!(opacity.choices.right(), frame.appearance().right() - INSET);
        assert!(frame.update().action.right() < frame.width - SCROLL_GUTTER);
    }
}
