use crate::app::{Draft, Root};
use crate::input::{FieldEvent, TextField};
use crate::reel;
use crate::smile::{Leaf, TALL};
use crate::theme::palette;
use crate::ui::*;
use gpui::{prelude::*, *};
use std::{io::Cursor, sync::Arc, time::Duration};
use tincan_core::{Command, Cue, Gif, Peek, has_gifs};

const PAUSE: Duration = Duration::from_millis(500);
const SIDE: u32 = 160;
const MOST_KEPT: usize = 6 * 1024 * 1024;
const CREDIT: f32 = 18.;
const LARGEST: Size<f32> = Size { width: 300., height: 260. };

struct Tile {
    gif: Gif,
    picture: Option<Arc<RenderImage>>,
}

pub struct Gifs {
    seek: Entity<TextField>,
    asked: Option<String>,
    tiles: Vec<Tile>,
    says: Option<&'static str>,
    pause: Task<()>,
    _typed: Subscription,
}

impl Gifs {
    pub fn new(window: &mut Window, cx: &mut Context<Root>) -> Self {
        let seek = cx.new(|cx| TextField::new("Search KLIPY", cx));
        let typed = cx.subscribe_in(&seek, window, |root, _, event, _, cx| match event {
            FieldEvent::Changed => {
                let pause = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PAUSE).await;
                    this.update(cx, |root, cx| root.ask_for_gifs(cx)).ok();
                });
                if let Some(tray) = &mut root.tray {
                    tray.gifs.pause = pause;
                }
            }
            FieldEvent::Submitted => root.ask_for_gifs(cx),
            _ => {}
        });
        Self { seek, asked: None, tiles: Vec::new(), says: None, pause: Task::ready(()), _typed: typed }
    }

    pub fn field(&self) -> &Entity<TextField> {
        &self.seek
    }

    pub fn forget(&mut self, cx: &mut App) {
        let pictures = self.tiles.drain(..).filter_map(|tile| tile.picture);
        pictures.for_each(|picture| cx.drop_image(picture, None));
    }
}

impl Root {
    pub fn gif_button(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let colors = palette(cx);
        (has_gifs() && !cfg!(target_os = "android")).then(|| {
            pressable(div().id("gifs"), "GIFs", cx)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(40.))
                .rounded(RADIUS)
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .hover(move |s| s.bg(colors.ink.opacity(0.14)))
                .active(|s| s.opacity(0.6))
                .tooltip(|_, cx| cx.new(|_| Tip("GIFs")).into())
                .child("GIF")
                .on_click(cx.listener(|root, _, window, cx| root.open_tray(Leaf::Gifs, window, cx)))
        })
    }

    pub fn gifs(&self, gifs: &Gifs, cx: &mut Context<Self>) -> Div {
        let colors = palette(cx);
        let tiles = gifs.tiles.iter().enumerate().map(|(ix, Tile { gif, picture })| {
            let label = if gif.title.is_empty() { "GIF".into() } else { gif.title.clone() };
            let link = gif.link.clone();
            let picture = picture.clone().map(|picture| {
                img(ImageSource::Render(picture)).id("picture").size_full().rounded(px(8.)).object_fit(ObjectFit::Cover)
            });
            pressable(div().id(("gif", ix)), label, cx)
                .flex_none()
                .w(px(118.))
                .h(px(92.))
                .overflow_hidden()
                .rounded(RADIUS)
                .bg(colors.ink.opacity(0.08))
                .active(|s| s.opacity(0.6))
                .children(picture)
                .on_click(cx.listener(move |root, _, window, cx| root.send_gif(link.clone(), window, cx)))
        });
        let grid = div().flex().flex_wrap().gap(px(3.)).children(tiles);
        let says = gifs.says.map(|says| {
            let says = div().px(px(20.)).text_center().text_color(colors.soft).child(says);
            div().absolute().inset_0().flex().items_center().justify_center().child(says)
        });
        let asked = gifs.asked.as_deref().unwrap_or_default();
        let grid =
            div().id(ElementId::Name(format!("gifs-{asked}").into())).size_full().overflow_y_scroll().child(grid);
        let credit = div().text_size(px(12.)).line_height(px(CREDIT)).text_color(colors.soft).child("Powered by KLIPY");
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().px(px(12.)).py(px(8.)).rounded(RADIUS).bg(colors.ink.opacity(0.08)).child(gifs.seek.clone()))
            .child(div().relative().h(px(TALL - CREDIT - 8.)).child(grid).children(says))
            .child(credit)
    }

    pub fn ask_for_gifs(&mut self, cx: &mut Context<Self>) {
        let online = self.people.saved.online;
        let Some(gifs) = self.tray.as_mut().map(|tray| &mut tray.gifs) else { return };
        let words = gifs.seek.read(cx).text().trim().to_owned();
        if !online {
            gifs.says = gifs.tiles.is_empty().then_some("You are set to be offline, so there are no GIFs to find.");
        } else if gifs.asked.as_ref() != Some(&words) {
            gifs.says = gifs.tiles.is_empty().then_some("Looking for GIFs");
            gifs.asked = Some(words.clone());
            self.handle.tell(Command::Gifs(words));
        }
        cx.notify();
    }

    pub fn found_gifs(&mut self, words: &str, found: Option<&[Gif]>, cx: &mut Context<Self>) {
        let Some(gifs) = self.tray.as_mut().map(|tray| &mut tray.gifs) else { return };
        if gifs.asked.as_deref() != Some(words) {
            return;
        }
        gifs.forget(cx);
        gifs.says = match found {
            Some([]) => Some("No GIF is called that."),
            Some(_) => None,
            None => Some("KLIPY does not answer. Press Enter to try again."),
        };
        if found.is_none() {
            gifs.asked = None;
        }
        for gif in found.unwrap_or_default() {
            self.handle.tell(Command::Peek(gif.small.clone()));
            gifs.tiles.push(Tile { gif: gif.clone(), picture: None });
        }
        cx.notify();
    }

    pub fn is_in_tray(&self, link: &str) -> bool {
        let mut tiles = self.tray.iter().flat_map(|tray| &tray.gifs.tiles);
        tiles.any(|tile| tile.picture.is_none() && tile.gif.small == link)
    }

    pub fn lay_in_tray(&mut self, link: String, peek: Arc<Peek>, cx: &mut Context<Self>) {
        let made = cx.background_spawn(async move {
            let bytes = peek.picture.as_deref()?;
            reel::read(Cursor::new(bytes), SIDE, MOST_KEPT)
                .inspect_err(|error| log::info!("a GIF is not shown: {error:#}"))
                .ok()
        });
        cx.spawn(async move |this, cx| {
            let Some(frames) = made.await else { return };
            this.update(cx, |root, cx| {
                let mut tiles = root.tray.iter_mut().flat_map(|tray| &mut tray.gifs.tiles);
                if let Some(tile) = tiles.find(|tile| tile.picture.is_none() && tile.gif.small == link) {
                    tile.picture = Some(Arc::new(RenderImage::new(frames)));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn send_gif(&mut self, link: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(place) = self.page {
            self.handle.tell(match self.draft {
                Draft::Reply(to) => Command::Reply(place, to, link),
                Draft::New | Draft::Edit(_) => Command::Say(place, link),
            });
            if self.can_write(place) {
                self.handle.tell(Command::Chime(Cue::Sent));
                if matches!(self.draft, Draft::Reply(_)) {
                    self.draft = Draft::New;
                }
            }
        }
        self.close_tray(window, cx);
    }
}

pub fn playing(picture: Arc<RenderImage>) -> AnyElement {
    let size = picture.size(0);
    let (wide, tall) = (size.width.0.max(1) as f32, size.height.0.max(1) as f32);
    let scale = (LARGEST.width / wide).min(LARGEST.height / tall);
    img(ImageSource::Render(picture))
        .id("gif")
        .w(px(wide * scale))
        .h(px(tall * scale))
        .max_w_full()
        .rounded(px(9.))
        .object_fit(ObjectFit::Contain)
        .into_any_element()
}
