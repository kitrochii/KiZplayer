use super::*;

impl App {
    pub(super) fn header(&mut self, ui: &mut Ui, r: Rect, narrow: bool) {
        let p = r.left_center();
        let word = |p, text: &str, size, color| {
            ui.painter()
                .text(p, Align2::LEFT_CENTER, text, face(size, true), color)
        };
        let size = if narrow { 18. } else { 22. };
        let mark = word(p, "KiZ", size + 1., self.accent());
        let player = word(mark.right_center(), "Player", size, fg(ui));
        let neo = word(
            player.right_center() + vec2(6., 0.),
            "NEO",
            size - 4.,
            self.accent(),
        );
        if hit(ui, rect(p.x, p.y - 17., neo.right() - p.x, 34.))
            .on_hover_text(crate::APP_TITLE)
            .clicked()
        {
            self.go(Page::Home)
        }
        let end = r.right_center();
        let mode = usize::from(self.studio);
        if narrow {
            let names = [msg::COVER, msg::MUSIC, msg::STUDIO];
            let active = if self.solo || self.narrow_cover {
                0
            } else {
                mode + 1
            };
            let row = at(end - vec2(123., 0.), 246., 35.);
            if let Some(i) = tabs(ui, row, &names, active, self.tint()) {
                self.solo = false;
                self.narrow_cover = i == 0;
                self.studio = i == 2;
            }
            return;
        }
        let active = if self.solo { usize::MAX } else { mode };
        let row = at(end - vec2(111., 0.), 144., 35.);
        if let Some(i) = tabs(ui, row, &[msg::PLAYER, msg::STUDIO], active, self.tint()) {
            self.solo = i == active;
            self.studio = i == 1;
        }
        let swap = end - vec2(15., 0.);
        if !self.solo && tool(ui, swap, "\u{e8a1}", msg::SWAP_PANELS, muted(ui)) {
            self.library.flip = !self.library.flip;
            self.dirty()
        }
    }
    pub(super) fn credits(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let a = self.accent();
        let painter = ui.painter();
        let question =
            painter.layout_no_wrap(tr(msg::COVER_QUESTION).into(), face(11.8, false), muted(ui));
        let action = painter.layout_no_wrap(tr(msg::CHANGE_STYLE).into(), face(11.8, true), a);
        let gap = 6.;
        let start = x - (question.size().x + gap + action.size().x) / 2.;
        let link = Rect::from_min_size(
            pos2(start + question.size().x + gap, y - action.size().y / 2.),
            action.size(),
        );
        painter.galley(pos2(start, y - question.size().y / 2.), question, muted(ui));
        painter.galley(link.min, action, a);
        if hit(ui, link.expand(3.))
            .on_hover_text(tr(ART[self.library.art % ART.len()]))
            .clicked()
        {
            self.cycle()
        }
        let source = &self.lyrics.source;
        if !self.lyrics.lines.is_empty() {
            center(
                ui,
                pos2(x, y + 18.),
                &format!("{} · {}", tr(msg::LYRICS_CREDIT), tr(source)),
                11.4,
                muted(ui),
            )
        }
        let project = ui.painter().text(
            pos2(x, y + 36.),
            Align2::CENTER_CENTER,
            concat!(env!("KIZPLAYER_NAME"), " · GitHub"),
            face(11.5, false),
            a,
        );
        if hit(ui, project.expand(3.)).clicked() {
            self.ctx
                .open_url(OpenUrl::new_tab("https://github.com/kitrochii/KiZplayer"))
        }
    }
    pub(super) fn cycle(&mut self) {
        self.library.art = (self.library.art + 1) % ART.len();
        self.dirty()
    }
}
