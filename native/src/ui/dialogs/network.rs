use super::*;

impl App {
    fn apply_network(&mut self) {
        network(
            self.library.proxy_port,
            self.library.fallback,
            self.library.direct,
        );
        self.dirty();
    }

    pub(super) fn network_settings(&mut self, ui: &mut Ui) -> bool {
        let mut close = false;
        ui.label(tr(msg::HTTP_PROXY));
        ui.small(tr(msg::PROXY_HINT));
        ui.small(tr(msg::TUN_HINT));
        if ui
            .checkbox(&mut self.library.direct, tr(msg::DIRECT_NO_PROXY))
            .changed()
        {
            self.apply_network();
        }
        ui.horizontal(|ui| {
            ui.label("127.0.0.1 :");
            ui.add_enabled(
                !self.checking && !self.library.direct,
                TextEdit::singleline(&mut self.proxy_input)
                    .hint_text("7890")
                    .desired_width(95.)
                    .char_limit(5),
            );
        });
        let port = proxy_port(&self.proxy_input);
        if port.is_none() {
            ui.colored_label(self.accent(), tr(msg::PORT_RANGE));
        }
        if ui
            .checkbox(&mut self.library.fallback, tr(msg::AUTO_REPLACE))
            .changed()
        {
            self.apply_network();
        }
        ui.small(tr(msg::NETWORK_TEST_HINT));
        ui.horizontal_wrapped(|ui| {
            for run in [false, true] {
                let name = if run { msg::APPLY_TEST } else { msg::SAVE };
                if ui
                    .add_enabled(!self.checking && port.is_some(), Button::new(tr(name)))
                    .clicked()
                {
                    self.library.proxy_port = port.unwrap();
                    self.apply_network();
                    if run {
                        self.check_network()
                    } else {
                        self.report.clear();
                        close = true;
                    }
                }
            }
        });
        if self.checking {
            ui.label(tr(msg::CHECKING_NETWORK));
        }
        for (service, status) in &self.report {
            ui.label(format!("{service}: {}", tr(status)));
        }
        if !self.report.is_empty() && ui.button(tr(msg::COPY_REPORT)).clicked() {
            ui.ctx().copy_text(
                self.report
                    .iter()
                    .map(|(s, v)| format!("{s}: {}", tr(v)))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }

        close
    }
}

fn proxy_port(input: &str) -> Option<u16> {
    if input.is_empty() {
        Some(0)
    } else {
        input.parse::<u16>().ok().filter(|&n| n != 0)
    }
}

#[test]
fn accepts_automatic_proxy_or_a_valid_port() {
    assert_eq!(proxy_port(""), Some(0));
    assert_eq!(proxy_port("7890"), Some(7890));
    assert_eq!(proxy_port("65535"), Some(65535));
    for bad in ["0", "-3", "65536", "abc"] {
        assert_eq!(proxy_port(bad), None);
    }
}
