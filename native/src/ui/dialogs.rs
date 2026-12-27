use super::*;

mod lyrics;
mod network;
mod playlists;

impl App {
    pub(super) fn dialog_ui(&mut self, ctx: &Context) {
        let Some(mut dlg) = self.dialog.take() else {
            return;
        };
        let kind = std::mem::discriminant(&dlg);
        let modal = Modal::new(Id::new(("dialog", kind))).show(ctx, |ui| {
            let width: f32 = if matches!(
                dlg,
                Dialog::Replace(_)
                    | Dialog::Import
                    | Dialog::CacheReport
                    | Dialog::Lyrics
                    | Dialog::Accounts
            ) {
                440.
            } else {
                365.
            };
            ui.set_width(width.min(ctx.screen_rect().width() - 36.));

            ui.set_max_height((ctx.screen_rect().height() - 40.).max(150.));
            ui.spacing_mut().interact_size.y = 30.;
            ui.spacing_mut().item_spacing = vec2(9., 11.);

            let mut close = self.dialog_header(ui, &dlg);
            ui.separator();
            ScrollArea::vertical()
                .id_salt(("dialog-body", kind))
                .max_height((ctx.screen_rect().height() - 105.).max(100.))
                .show(ui, |ui| {
                    close |= ui
                        .vertical_centered(|ui| self.dialog_body(ui, &mut dlg))
                        .inner;
                });
            close
        });

        if !modal.inner && !modal.should_close() && self.dialog.is_none() {
            self.dialog = Some(dlg);
            return;
        }
        if let Dialog::Replace(picker) = &dlg {
            self.deck.end_preview();
            if picker.is_import() {
                self.dialog = Some(Dialog::Import);
            }
        }
        if matches!(dlg, Dialog::CacheReport) && self.cache.as_ref().is_some_and(|job| job.finished)
        {
            self.cache = None;
        }
        self.dirty();
    }

    fn dialog_header(&self, ui: &mut Ui, dlg: &Dialog) -> bool {
        let title = match dlg {
            Dialog::Replace(_) => msg::REPLACE_TRACK,
            Dialog::Network => msg::NETWORK,
            Dialog::Accounts => msg::BROWSER_LOGIN,
            Dialog::Unavailable(..) => msg::DOWNLOAD_FAILED,
            Dialog::CacheReport => msg::CACHE_ERRORS,
            Dialog::Import => msg::IMPORT,
            Dialog::Lyrics => msg::SONG_LYRICS,
            Dialog::Create(_) => msg::CREATE_PLAYLIST,
            Dialog::Rename(_) => msg::RENAME,
            Dialog::Delete(_) => msg::CONFIRM_DELETE,
            Dialog::Add(_) => msg::ADD_TO_PLAYLIST,
        };
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
        let url = match dlg {
            Dialog::Unavailable(t, _) => t.link(),
            _ => None,
        };
        let heading = tr(title);
        let font = face(18., true);
        if let (Some(url), Some((prefix, word))) = (url, heading.rsplit_once(' ')) {
            let width = ui
                .painter()
                .layout_no_wrap(heading.into(), font.clone(), fg(ui))
                .size()
                .x;
            let start = header.center() - vec2(width / 2., 0.);
            let text = ui.painter().text(
                start,
                Align2::LEFT_CENTER,
                format!("{prefix} "),
                font.clone(),
                fg(ui),
            );
            let link = ui.painter().text(
                text.right_center(),
                Align2::LEFT_CENTER,
                word,
                font,
                self.accent(),
            );
            let b = hit(ui, link.expand(3.)).on_hover_text(tr(msg::OPEN_TRACK));
            ui.painter().line_segment(
                [link.left_bottom(), link.right_bottom()],
                Stroke::new(1_f32, if b.hovered() { fg(ui) } else { self.accent() }),
            );
            if b.clicked() {
                ui.ctx().open_url(OpenUrl::new_tab(url));
            }
        } else {
            ui.painter().text(
                header.center(),
                Align2::CENTER_CENTER,
                heading,
                font,
                fg(ui),
            );
        }

        ui.put(
            at(header.right_center() - vec2(15., 0.), 30., 30.),
            Button::new("×"),
        )
        .clicked()
    }

    fn dialog_body(&mut self, ui: &mut Ui, dlg: &mut Dialog) -> bool {
        match dlg {
            Dialog::Accounts => self.accounts_panel(ui),
            Dialog::Import => self.import_panel(ui),
            Dialog::Replace(picker) => {
                let Some(t) = picker.show(ui, self) else {
                    return false;
                };
                self.deck.end_preview();
                picker.apply(self, t);
                true
            }
            Dialog::Network => self.network_settings(ui),
            Dialog::Unavailable(t, reason) => self.unavailable_actions(ui, t, reason),
            Dialog::CacheReport => self.cache_report(ui),
            Dialog::Lyrics => self.lyrics_dialog(ui),
            Dialog::Create(_) | Dialog::Rename(_) => self.playlist_name(ui, dlg),
            Dialog::Add(track) => self.add_to_playlist(ui, track),
            Dialog::Delete(index) => self.confirm_delete(ui, *index),
        }
    }

    fn unavailable_actions(&mut self, ui: &mut Ui, t: &Track, reason: &str) -> bool {
        if let Some(left) = self.skip_seconds() {
            ui.small(format!("{} {left} {}", tr(msg::NEXT_IN), tr(msg::SECONDS)));
        }
        ui.label(RichText::new(format!("{} — {}", t.artist, t.title)).strong());
        ui.label(RichText::new(tr(reason)).color(muted(ui)));
        if crate::browser::target(t).is_some() && ui.button(tr(msg::BROWSER_LOGIN)).clicked() {
            self.dialog = Some(Dialog::Accounts);
            return true;
        }
        if let Some(action) = symbols::actions(ui, self.accent()) {
            match action {
                0 => self.dialog = Some(Dialog::Network),
                1 => self.start_exact(t.clone()),
                2 => {
                    self.dialog = Some(replace::Picker::alternate(
                        t,
                        self.replacement_query(),
                        &self.ctx,
                    ))
                }
                _ => {
                    if self.queue.len() > 1 {
                        self.step(1)
                    }
                }
            }
            return true;
        }

        false
    }

    fn cache_report(&mut self, ui: &mut Ui) -> bool {
        if let Some(job) = &self.cache {
            ScrollArea::vertical()
                .min_scrolled_height(190.)
                .max_height(240.)
                .show(ui, |ui| {
                    for (t, error) in &job.failed {
                        let title = format!("{} — {}", t.artist, t.title);
                        if let Some(url) = t.link() {
                            ui.hyperlink_to(title, url);
                        } else {
                            ui.label(title);
                        }
                        ui.small(tr(error));
                    }
                });
            if ui.button(tr(msg::RETRY)).clicked() {
                self.retry_cache();
                return true;
            }
        }

        false
    }
}
