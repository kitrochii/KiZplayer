use super::*;

impl App {
    pub(super) fn lyrics_dialog(&mut self, ui: &mut Ui) -> bool {
        let list_height = (ui.ctx().screen_rect().height()
            - if self.finder.status.is_empty() {
                256.
            } else {
                297.
            })
        .clamp(160., 590.);
        let title = ui.add(
            TextEdit::singleline(&mut self.finder.title)
                .hint_text(tr(msg::SONG_TITLE))
                .desired_width(f32::INFINITY)
                .char_limit(180),
        );
        ui.horizontal(|ui| {
            let artist = ui.add(
                TextEdit::singleline(&mut self.finder.artist)
                    .hint_text(tr(msg::OPTIONAL_ARTIST))
                    .desired_width(ui.available_width() - 183.)
                    .char_limit(150),
            );
            if ui
                .add_enabled(
                    !self.finder.pending && !self.finder.title.trim().is_empty(),
                    Button::new(tr(msg::FIND)),
                )
                .clicked()
                || ((title.lost_focus() || artist.lost_focus())
                    && ui.input(|i| i.key_pressed(Key::Enter)))
            {
                self.find_words();
            }
            if ui
                .add_enabled(!self.finder.pending, Button::new(tr(msg::AUTO_SEARCH)))
                .clicked()
            {
                self.refresh_lyrics(true);
            }
        });
        if !self.finder.status.is_empty() {
            ui.label(tr(&self.finder.status));
        }

        if !self.finder.results.is_empty() {
            self.lyric_choices(ui, list_height);
            return false;
        }
        let jump = if self.lyrics.lines.is_empty() {
            None
        } else {
            self.lyric_lines(ui, list_height)
        };
        if let Some(time) = jump {
            self.seek(time);
            return true;
        }
        if ui.button(tr(msg::OPEN_LYRICS)).clicked() {
            self.import_lyrics()
        }
        false
    }

    fn lyric_choices(&mut self, ui: &mut Ui, list_height: f32) {
        let mut pick = None;
        ScrollArea::vertical()
            .id_salt("lyric_choices")
            .min_scrolled_height(list_height + 40.)
            .max_height(list_height + 40.)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, c) in self.finder.results.iter().enumerate() {
                    let kind = if c.timed { "LRC" } else { "TXT" };
                    if ui
                        .button(format!(
                            "{kind} · {} · {} — {}",
                            clock(c.duration as f64),
                            c.artist,
                            c.title
                        ))
                        .clicked()
                    {
                        pick = Some(i);
                    }
                }
            });
        if let Some(i) = pick {
            self.select_words(i);
        }
    }

    fn lyric_lines(&mut self, ui: &mut Ui, list_height: f32) -> Option<f64> {
        let pos = self.pos();
        let tint = self.lyric_accent(ui.visuals().window_fill);
        let mut jump = None;
        let active = self
            .lyrics
            .lines
            .partition_point(|s| s.0 <= pos)
            .saturating_sub(1);
        ScrollArea::vertical()
            .min_scrolled_height(list_height)
            .max_height(list_height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, (time, line)) in self.lyrics.lines.iter().enumerate() {
                    if self.lyrics.timed {
                        if ui
                            .selectable_label(active == i, {
                                let label = RichText::new(format!("{}   {}", clock(*time), line));
                                if self.library.adaptive_lyrics && active == i {
                                    label.color(tint)
                                } else {
                                    label
                                }
                            })
                            .clicked()
                        {
                            jump = Some(*time)
                        }
                    } else if self.library.adaptive_lyrics {
                        ui.colored_label(tint, line);
                    } else {
                        ui.label(line);
                    }
                }
            });

        jump
    }
}
