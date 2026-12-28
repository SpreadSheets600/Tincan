use crate::app::Root;
use crate::card::acts;
use crate::linen::{bordered, forget, sample};
use crate::sheet::{Sheet, Tab};
use crate::stitch::{EDGES, SHAPES, YARNS};
use crate::theme::palette;
use crate::ui::*;
use gpui::{prelude::*, *};
use tincan_core::{Border, Command, Profile};

const LARGE: f32 = 112.;
const SMALL: f32 = 44.;
const OWN: &str = "From your key";

impl Root {
    pub fn choose_border(&mut self, cx: &mut Context<Self>) {
        self.show_sheet(Sheet::Border(self.my_profile().border), cx);
    }

    fn try_border(&mut self, border: Border, cx: &mut Context<Self>) {
        if let Some(me) = self.me {
            forget(me, cx);
        }
        self.sheet = Some(Sheet::Border(border));
        cx.notify();
    }

    fn use_border(&mut self, border: Border, window: &mut Window, cx: &mut Context<Self>) {
        self.handle.tell(Command::Profile(Profile { border, ..self.my_profile() }));
        self.open_settings(Tab::You, window, cx);
    }

    pub fn borders(&self, border: Border, cx: &mut Context<Self>) -> Div {
        let Some(me) = self.me else { return div() };
        let save = button("use-border", "Use it", Tone::Thread, cx)
            .on_click(cx.listener(move |root, _, window, cx| root.use_border(border, window, cx)));
        let back = button("no-border", "Back", Tone::Quiet, cx)
            .on_click(cx.listener(|root, _, window, cx| root.open_settings(Tab::You, window, cx)));
        let about = div()
            .flex_1()
            .min_w(px(200.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .text_color(palette(cx).soft)
                    .child("Pick a shape, a stitch and a thread. Friends see it at once."),
            )
            .child(acts().child(save).child(back));
        let shapes = [OWN].into_iter().chain(SHAPES).collect();
        let edges = EDGES.iter().map(|edge| edge.name).collect();
        let yarns = [OWN].into_iter().chain(YARNS.iter().map(|(name, _)| *name)).collect();
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(div().flex().flex_wrap().items_center().gap(px(20.)).child(bordered(me, LARGE, border)).child(about))
            .child(self.border_choices("Shape", shapes, border.shape, |border, shape| Border { shape, ..border }, cx))
            .child(self.border_choices("Stitch", edges, border.edge, |border, edge| Border { edge, ..border }, cx))
            .child(self.border_choices("Thread", yarns, border.yarn, |border, yarn| Border { yarn, ..border }, cx))
    }

    fn border_choices(
        &self,
        heading: &'static str,
        names: Vec<&'static str>,
        chosen: u8,
        with: fn(Border, u8) -> Border,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = palette(cx);
        let choices = names.into_iter().zip(0_u8..).map(|(name, nth)| {
            let on = nth == chosen;
            pressable(div().id((heading, usize::from(nth))), format!("{heading}: {name}"), cx)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .p(px(4.))
                .rounded(px(14.))
                .when(on, |el| el.bg(colors.thread.opacity(0.18)).border_color(colors.thread))
                .hover(|s| s.bg(colors.ink.opacity(0.1)))
                .children(self.me.map(|me| sample(me, SMALL, with(Border::default(), nth))))
                .on_click(cx.listener(move |root, _, _, cx| {
                    if let Some(Sheet::Border(border)) = root.sheet {
                        root.try_border(with(border, nth), cx);
                    }
                }))
        });
        let choices = div().flex().flex_wrap().gap(px(4.)).children(choices);
        div().flex().flex_col().gap(px(6.)).child(div().font_weight(FontWeight::SEMIBOLD).child(heading)).child(choices)
    }
}
