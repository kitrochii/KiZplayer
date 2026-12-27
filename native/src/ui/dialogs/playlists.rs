use super::*;

impl App {
    pub(super) fn playlist_name(&mut self, ui: &mut Ui, dlg: &Dialog) -> bool {
        let input = ui.add(
            TextEdit::singleline(&mut self.name)
                .hint_text(tr(msg::NAME))
                .char_limit(55)
                .desired_width(345.),
        );
        input.request_focus();
        let name = self.name.trim();
        let save = ui.button(tr(msg::SAVE)).clicked() || ui.input(|i| i.key_pressed(Key::Enter));
        if !save || name.is_empty() {
            return false;
        }
        match dlg {
            Dialog::Rename(i) => {
                if let Some(list) = self.library.lists.get_mut(*i) {
                    list.name = name.to_owned();
                }
            }
            Dialog::Create(track) => {
                self.library.lists.push(List {
                    name: name.to_owned(),
                    tracks: track.clone().into_iter().collect(),
                });
                if track.is_none() {
                    self.go(Page::List(self.library.lists.len() - 1));
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn add_to_playlist(&mut self, ui: &mut Ui, t: &Track) -> bool {
        let mut close = false;
        ui.label(format!("{} — {}", t.artist, t.title));
        ScrollArea::vertical().max_height(255.).show(ui, |ui| {
            for l in &mut self.library.lists {
                let exists = l.tracks.iter().any(|x| x.same(t));
                if ui.add_enabled(!exists, Button::new(&l.name)).clicked() {
                    l.tracks.push(t.clone());
                    close = true
                }
            }
        });
        if ui.button(tr(msg::NEW_PLAYLIST_ACTION)).clicked() {
            self.name.clear();
            self.dialog = Some(Dialog::Create(Some(t.clone())));
            close = true
        }

        close
    }

    pub(super) fn confirm_delete(&mut self, ui: &mut Ui, index: usize) -> bool {
        let Some(list) = self.library.lists.get(index) else {
            return true;
        };
        ui.label(&list.name);
        if !ui.button(tr(msg::DELETE)).clicked() {
            return false;
        }
        self.library.lists.remove(index);
        self.go(Page::Home);
        true
    }
}
