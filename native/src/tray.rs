use crate::lang::{msg, tr};
use eframe::egui::Context;
use std::sync::mpsc;

#[derive(Clone, Copy)]
pub enum Action {
    Open,
    Toggle,
    Quit,
}
const ITEMS: [(&str, Action); 3] = [
    (msg::OPEN_PLAYER, Action::Open),
    (msg::PLAY_PAUSE, Action::Toggle),
    (msg::QUIT, Action::Quit),
];

#[derive(Clone)]
struct Sender(Context, mpsc::Sender<Action>, #[cfg(not(windows))] bool);
fn symbol(playing: bool) -> image::RgbaImage {
    image::RgbaImage::from_fn(32, 32, |x, y| {
        let d = (y as i32 - 16).unsigned_abs();
        let on = if playing {
            (6..26).contains(&x) && (6..26).contains(&y)
        } else {
            x >= 7 && x + 2 * (d * 4 / 5) <= 27
        };
        image::Rgba(if on {
            [198, 185, 255, 255]
        } else if (x as i32 - 16).pow(2) + d.pow(2) as i32 <= 255 {
            [22, 18, 34, 255]
        } else {
            [0; 4]
        })
    })
}
impl Sender {
    fn send(&self, a: Action) {
        let _ = self.1.send(a);
        self.0.request_repaint();
    }
}
pub struct Tray {
    icon: Option<Icon>,
    pub events: mpsc::Receiver<Action>,
    pub hidden: bool,
    pub quitting: bool,
    playing: bool,
}
impl Tray {
    pub fn playback(&mut self, playing: bool) {
        if self.playing == playing {
            return;
        }
        self.playing = playing;
        if let Some(icon) = &self.icon {
            #[cfg(windows)]
            if let Ok(img) = tray_icon::Icon::from_rgba(symbol(playing).into_raw(), 32, 32) {
                let _ = icon.0.set_icon(Some(img));
            }
            #[cfg(not(windows))]
            let _ = icon.update(move |s| s.2 = playing);
        }
    }
    pub fn translate(&self) {
        if let Some(icon) = &self.icon {
            #[cfg(windows)]
            for (item, (label, _)) in icon.1.iter().zip(ITEMS) {
                item.set_text(tr(label))
            }
            #[cfg(not(windows))]
            let _ = icon.update(|_| ());
        }
    }
    // Hidden Win32 windows receive no automatic WM_PAINT. Keep the queue,
    // export and menu responsive without drawing the terminal at full speed.
    #[cfg(windows)]
    pub fn set_hidden(&mut self, frame: &eframe::Frame, hide: bool) -> bool {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
        const TIMER: usize = 0x4b495a;
        unsafe extern "system" fn wake(hwnd: HWND, _: u32, _: usize, _: u32) {
            unsafe {
                PostMessageW(hwnd, WM_PAINT, 0, 0);
            }
        }
        let Ok(handle) = frame.window_handle() else {
            return false;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return false;
        };
        let hwnd = handle.hwnd.get() as HWND;
        // Both the timer and callback belong to the window's UI thread.
        // Destroying the window also removes any pending window timer.
        unsafe {
            if hide {
                if SetTimer(hwnd, TIMER, 200, Some(wake)) == 0 {
                    return false;
                }
            } else if self.hidden {
                KillTimer(hwnd, TIMER);
            }
        }
        self.hidden = hide;
        true
    }
    #[cfg(not(windows))]
    pub fn set_hidden(&mut self, _: &eframe::Frame, hide: bool) -> bool {
        self.hidden = hide;
        true
    }
    pub fn new(ctx: Context) -> Self {
        let (tx, events) = mpsc::channel();
        Self {
            icon: create(Sender(
                ctx,
                tx,
                #[cfg(not(windows))]
                false,
            )),
            playing: false,
            events,
            hidden: false,
            quitting: false,
        }
    }
    pub fn available(&self) -> bool {
        #[cfg(windows)]
        return self.icon.is_some();
        #[cfg(not(windows))]
        self.icon.as_ref().is_some_and(|h| !h.is_closed())
    }
}

#[cfg(windows)]
type Icon = (tray_icon::TrayIcon, Vec<tray_icon::menu::MenuItem>);
#[cfg(windows)]
fn create(sender: Sender) -> Option<Icon> {
    use tray_icon::{
        menu::{Menu, MenuEvent, MenuItem},
        MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent,
    };
    let menu = Menu::new();
    let mut ids = vec![];
    let mut items = vec![];
    for (label, action) in ITEMS {
        let item = MenuItem::new(tr(label), true, None);
        menu.append(&item).ok()?;
        ids.push((item.id().clone(), action));
        items.push(item);
    }
    let img = symbol(false);
    let (w, h) = img.dimensions();
    let icon = TrayIconBuilder::new()
        .with_tooltip(crate::APP_NAME)
        .with_icon(tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()?)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .ok()?;
    let open = sender.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            open.send(Action::Toggle)
        }
    }));
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        if let Some((_, a)) = ids.iter().find(|(id, _)| id == &e.id) {
            sender.send(*a)
        }
    }));
    Some((icon, items))
}

#[cfg(not(windows))]
type Icon = ksni::blocking::Handle<Sender>;
#[cfg(not(windows))]
fn create(sender: Sender) -> Option<Icon> {
    use ksni::blocking::TrayMethods;
    sender.spawn().ok()
}
#[cfg(not(windows))]
impl ksni::Tray for Sender {
    fn id(&self) -> String {
        "KiZplayer".into()
    }
    fn title(&self) -> String {
        crate::APP_NAME.into()
    }
    fn activate(&mut self, _: i32, _: i32) {
        self.send(Action::Toggle)
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        self.send(Action::Open);
        false
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let img = symbol(self.2);
        let (w, h) = img.dimensions();
        let mut data = img.into_raw();
        for pixel in data.chunks_exact_mut(4) {
            pixel.rotate_right(1)
        }
        vec![ksni::Icon {
            width: w as i32,
            height: h as i32,
            data,
        }]
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        ITEMS
            .into_iter()
            .map(|(label, a)| {
                ksni::menu::StandardItem {
                    label: tr(label).into(),
                    activate: Box::new(move |s: &mut Self| s.send(a)),
                    ..Default::default()
                }
                .into()
            })
            .collect()
    }
}
