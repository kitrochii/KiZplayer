use super::*;

impl App {
    pub(super) fn transport(&mut self, ui: &mut Ui, r: Rect, narrow: bool) {
        fill(ui, r, 16, panel_color(ui));
        let y = r.top() + 36.;
        let cx = r.center().x;
        let x = r.left() + 18.;
        let end = r.right() - 18.;
        let text_width = if narrow {
            end - x - 313.
        } else {
            cx - x - 270.
        };
        self.now_playing(ui, x, y, text_width.max(1.));
        let controls_y = if narrow { r.top() + 84. } else { y };
        self.playback_buttons(ui, cx, controls_y);
        self.playback_modes(ui, cx, end, controls_y, narrow);
        self.volume_controls(ui, end, y);
        if tool(
            ui,
            pos2(end - 10., y),
            if self.focus { "\u{e73f}" } else { "\u{e740}" },
            msg::FULLSCREEN,
            muted(ui),
        ) {
            self.focus = !self.focus;
            self.ctx
                .send_viewport_cmd(ViewportCommand::Fullscreen(self.focus))
        }
        self.seek_bar(ui, x, end, r.bottom() - 26.);
    }

    fn now_playing(&mut self, ui: &mut Ui, x: f32, y: f32, max_width: f32) {
        let t = &self.current;
        let request_cover = self.thumb(ui, t, rect(x, y - 23., 46., 46.));
        if let Some(link) = t.link() {
            if hit(ui, rect(x, y - 23., 46., 46.))
                .on_hover_text(tr(msg::OPEN_TRACK))
                .clicked()
            {
                ui.ctx().open_url(OpenUrl::new_tab(link))
            }
        }
        let artist = if self.deck.tab.is_some() {
            tr(if self.busy {
                msg::TAB_WAITING
            } else {
                msg::BROWSER_AUDIO
            })
        } else if self.busy {
            tr(msg::LOADING)
        } else {
            t.display_artist()
        };
        let width = |text: &str, size, bold| {
            ui.painter()
                .layout_no_wrap(text.into(), face(size, bold), fg(ui))
                .size()
                .x
        };
        let text_width = width(&t.title, 15.5, true)
            .max(width(artist, 12.8, false))
            .min(max_width)
            .ceil();
        let heart_x = x + 59. + text_width + 24.;
        let toggle_like = self.heart(ui, pos2(heart_x, y), self.original());
        label(
            ui,
            pos2(x + 59., y - 10.),
            text_width,
            &t.title,
            15.5,
            true,
            fg(ui),
        );
        label(
            ui,
            pos2(x + 59., y + 11.),
            text_width,
            artist,
            12.8,
            false,
            muted(ui),
        );
        if request_cover.is_some() {
            self.request_current_cover();
        }
        if toggle_like {
            self.like(self.original().clone());
        }
        if tool(
            ui,
            pos2(heart_x + 32., y),
            PLUS,
            msg::ADD_TO_PLAYLIST,
            muted(ui),
        ) {
            self.dialog = Some(Dialog::Add(self.original().clone()))
        }
    }

    fn playback_buttons(&mut self, ui: &mut Ui, cx: f32, y: f32) {
        if tool(ui, pos2(cx - 101., y), "\u{e892}", msg::PREVIOUS, muted(ui)) {
            self.step(-1)
        }
        for sign in [-1., 1.] {
            let p = pos2(cx + sign * 54., y);
            let b = hit(ui, at(p, 34., 34.)).on_hover_text(tr(if sign < 0. {
                msg::BACK_FIVE
            } else {
                msg::FORWARD_FIVE
            }));
            skip_icon(ui, p, sign, if b.hovered() { fg(ui) } else { muted(ui) });
            if b.clicked() {
                self.seek(self.pos() + sign as f64 * 5.)
            }
        }
        let play = at(pos2(cx, y), 51., 41.);
        let b = hit(ui, play).on_hover_text(tr(if self.busy {
            msg::CANCEL
        } else {
            msg::PLAY_PAUSE_SHORTCUT
        }));
        fill(
            ui,
            play,
            16,
            if b.hovered() { hover(ui) } else { self.tint() },
        );
        if self.busy {
            icon(ui, play.center(), CLOSE, 15., fg(ui))
        } else if self.playing() {
            for off in [-4., 4.] {
                fill(ui, at(pos2(cx + off, y), 4., 15.), 1, fg(ui))
            }
        } else {
            ui.painter().add(Shape::convex_polygon(
                vec![
                    pos2(cx - 5., y - 8.),
                    pos2(cx - 5., y + 8.),
                    pos2(cx + 8., y),
                ],
                fg(ui),
                Stroke::NONE,
            ));
        }
        if b.clicked() {
            self.toggle()
        }
        if tool(ui, pos2(cx + 101., y), "\u{e893}", msg::NEXT, muted(ui)) {
            self.step(1)
        }
    }

    fn playback_modes(&mut self, ui: &mut Ui, cx: f32, end: f32, y: f32, narrow: bool) {
        let a = self.accent();
        if tool(
            ui,
            pos2(if narrow { cx - 153. } else { end - 223. }, y),
            "\u{e8b1}",
            msg::SHUFFLE,
            if self.library.shuffle { a } else { muted(ui) },
        ) {
            self.library.shuffle = !self.library.shuffle;
            self.reset_shuffle();
            self.dirty()
        }
        let p = pos2(if narrow { cx + 153. } else { end - 190. }, y);
        let tip = match self.library.repeat {
            Repeat::Off => msg::REPEAT_OFF,
            Repeat::All => msg::REPEAT_ALL,
            Repeat::One => msg::REPEAT_ONE,
        };
        let repeat = hit(ui, at(p, 30., 30.)).on_hover_text(tr(tip));
        if repeat.hovered() {
            fill(ui, repeat.rect, 15, soft(ui))
        }
        let color = if self.library.repeat != Repeat::Off {
            a
        } else if repeat.hovered() {
            fg(ui)
        } else {
            muted(ui)
        };
        let stroke = Stroke::new(1.45_f32, color);
        for sign in [-1., 1.] {
            let v = |x, y| p + vec2(x, y) * sign;
            ui.painter().add(Shape::line(
                vec![
                    v(-8., 1.),
                    v(-8., -3.),
                    v(-7., -5.),
                    v(-5., -6.),
                    v(6., -6.),
                ],
                stroke,
            ));
            ui.painter().add(Shape::line(
                vec![v(3., -9.), v(6., -6.), v(3., -3.)],
                stroke,
            ));
        }
        if self.library.repeat == Repeat::One {
            ui.painter()
                .text(p, Align2::CENTER_CENTER, "1", face(10., true), color);
        }
        if repeat.clicked() {
            self.cycle_repeat()
        }
    }

    fn volume_controls(&mut self, ui: &mut Ui, end: f32, y: f32) {
        let a = self.accent();
        if tool(
            ui,
            pos2(end - 154., y),
            if self.library.volume == 0. {
                "\u{e74f}"
            } else {
                "\u{e767}"
            },
            msg::SOUND,
            muted(ui),
        ) {
            if self.library.volume == 0. {
                self.volume(self.stored_volume)
            } else {
                self.volume(0.)
            }
        }
        if let Some(v) = slider(
            ui,
            rect(end - 133., y - 12., 52., 24.),
            self.library.volume,
            a,
            true,
        ) {
            self.volume(v)
        }
        let mut percent = (self.library.volume * 100.).round() as u8;
        let bounds = rect(end - 76., y - 14., 46., 28.);
        let mut field = child(ui, bounds, "volume-percent");
        field.spacing_mut().button_padding = vec2(1., 1.);
        field.spacing_mut().interact_size = bounds.size();
        field.style_mut().override_font_id = Some(face(12.5, true));
        let idle = &mut field.visuals_mut().widgets.inactive;
        idle.weak_bg_fill = C::TRANSPARENT;
        idle.bg_stroke = Stroke::NONE;
        idle.fg_stroke.color = if percent == 0 { muted(ui) } else { a };
        let value = field
            .put(
                bounds,
                DragValue::new(&mut percent)
                    .range(0..=100)
                    .speed(1.)
                    .suffix("%"),
            )
            .on_hover_text(tr(msg::VOLUME_HINT));
        if value.changed() {
            self.volume(percent as f32 / 100.);
        }
    }

    fn seek_bar(&mut self, ui: &mut Ui, x: f32, end: f32, sy: f32) {
        let a = self.accent();
        let pos = self.pos();
        let dur = self.deck.duration;
        for (xx, time) in [(x + 18., pos), (end - 18., dur)] {
            ui.painter().text(
                pos2(xx, sy),
                Align2::CENTER_CENTER,
                clock(time),
                FontId::monospace(12.5),
                muted(ui),
            );
        }
        if let Some(v) = slider(
            ui,
            rect(x + 53., sy - 12., end - x - 106., 24.),
            (pos / dur.max(1.)) as f32,
            a,
            false,
        ) {
            self.seek(dur * v as f64)
        }
    }
}
