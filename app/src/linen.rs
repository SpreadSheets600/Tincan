use crate::stitch::{self, Linen};
use crate::theme::palette;
use crate::ui::title;
use gpui::{prelude::*, *};
use image::{Frame, RgbaImage};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};
use tincan_core::{Border, EndpointId, Safety};

const TILE: f32 = 96.;

pub type Places = Rc<RefCell<HashMap<EndpointId, Bounds<Pixels>>>>;

#[derive(PartialEq, Eq, Hash)]
enum Piece {
    Patch(EndpointId, usize, Border),
    Sample(EndpointId, usize, Border),
    Medal(usize, usize),
    Letters(SharedString, u32, u32),
    Sampler([u8; 32], usize, bool),
    Weave(usize),
}

thread_local! {
    static KIT: RefCell<HashMap<Piece, Arc<RenderImage>>> = RefCell::default();
    static FACES: RefCell<HashMap<EndpointId, (Option<RgbaImage>, Border)>> = RefCell::default();
}

pub fn show_face(id: EndpointId, photo: Option<RgbaImage>, border: Border, cx: &mut App) {
    FACES.with_borrow_mut(|faces| faces.insert(id, (photo, border)));
    forget(id, cx);
}

pub fn forget(id: EndpointId, cx: &mut App) {
    let old: Vec<_> = KIT.with_borrow_mut(|kit| {
        kit.extract_if(|piece, _| matches!(piece, Piece::Patch(whose, ..) if *whose == id))
            .map(|(_, image)| image)
            .collect()
    });
    old.into_iter().for_each(|image| cx.drop_image(image, None));
}

fn made(piece: Piece, make: impl FnOnce() -> Linen) -> Arc<RenderImage> {
    KIT.with_borrow_mut(|kit| {
        let image = kit.entry(piece).or_insert_with(|| {
            let linen = make();
            let pixels = RgbaImage::from_raw(linen.width as u32, linen.height as u32, linen.bgra());
            Arc::new(RenderImage::new(vec![Frame::new(pixels.unwrap_or_default())]))
        });
        image.clone()
    })
}

fn lay(at: Point<Pixels>, image: Arc<RenderImage>, window: &mut Window) {
    let scale = window.scale_factor();
    let size = image.size(0).map(|side| px(side.0 as f32 / scale));
    let bounds = Bounds::new(at, size);
    window.paint_image(bounds, bounds, Corners::default(), image, 0, false).ok();
}

pub fn patch(id: EndpointId, side: f32) -> Div {
    face(id, side, None)
}

pub fn bordered(id: EndpointId, side: f32, border: Border) -> Div {
    face(id, side, Some(border))
}

fn face(id: EndpointId, side: f32, border: Option<Border>) -> Div {
    let sew = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let size = (side * window.scale_factor()).round() as usize;
        let image = FACES.with_borrow(|faces| {
            let face = faces.get(&id);
            let photo = face.and_then(|(photo, _)| photo.as_ref());
            let border = border.or(face.map(|(_, border)| *border)).unwrap_or_default();
            made(Piece::Patch(id, size, border), || stitch::patch(id.as_bytes(), size, photo, border))
        });
        lay(bounds.origin, image, window);
    };
    div().relative().flex_none().size(px(side)).child(canvas(|_, _, _| (), sew).size_full())
}

pub fn sample(id: EndpointId, side: f32, border: Border) -> Div {
    let sew = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let size = (side * window.scale_factor()).round() as usize;
        let make = || stitch::bare(id.as_bytes(), size, None, border);
        lay(bounds.origin, made(Piece::Sample(id, size, border), make), window);
    };
    div().relative().flex_none().size(px(side)).child(canvas(|_, _, _| (), sew).size_full())
}

pub fn medal(which: usize, side: f32) -> Div {
    let sew = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let size = (side * window.scale_factor()).round() as usize;
        lay(bounds.origin, made(Piece::Medal(which, size), || stitch::medal(which, size)), window);
    };
    div().relative().flex_none().size(px(side)).child(canvas(|_, _, _| (), sew).size_full())
}

pub fn placed(patch: Div, id: EndpointId, places: &Places) -> Div {
    let places = places.clone();
    let note = move |bounds, _: &mut Window, _: &mut App| {
        places.borrow_mut().insert(id, bounds);
    };
    patch.child(canvas(note, |_, _, _, _| ()).absolute().inset_0())
}

pub fn sewn(text: impl Into<SharedString>, cell: f32, color: Hsla) -> AnyElement {
    let text = text.into();
    if !stitch::can_stitch(&text) {
        return title(text, cell * 8.).text_color(color).max_w_full().into_any_element();
    }
    let thread = u32::from(Rgba::from(color)) >> 8;
    let (name, label) = (ElementId::Name(text.clone()), text.clone());
    let wide = stitch::span(&text) as f32 * cell;
    let sew = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let cell = cell * window.scale_factor();
        let piece = Piece::Letters(text.clone(), (cell * 16.) as u32, thread);
        lay(bounds.origin, made(piece, || stitch::letters(&text, cell, stitch::rgb(thread))), window);
    };
    div()
        .id(name)
        .role(Role::Heading)
        .aria_label(label)
        .flex_none()
        .w(px(wide))
        .h(px(cell * 8.))
        .child(canvas(|_, _, _| (), sew).size_full())
        .into_any_element()
}

pub fn sampler(safety: Safety, side: f32, cx: &App) -> Div {
    let dark = palette(cx).dark;
    let colors = if dark { [0, 0xF2483F, 0xFFE59A, 0x7FB4F5] } else { [0, 0xD42A2E, 0x1D3F94, 0x1E6B4C] };
    let sew = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let size = (side * window.scale_factor()).round() as usize;
        let make = || stitch::sampler(&safety.0, size, colors.map(stitch::rgb));
        lay(bounds.origin, made(Piece::Sampler(safety.0, size, dark), make), window);
    };
    div().flex_none().size(px(side)).child(canvas(|_, _, _| (), sew).size_full())
}

pub fn cloth(cx: &App) -> impl IntoElement + use<> {
    let ground = palette(cx).ground;
    let lay_out = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        window.paint_quad(fill(bounds, ground));
        let scale = window.scale_factor();
        let size = (TILE * scale).round() as usize;
        let tile = made(Piece::Weave(size), || stitch::weave(size, 5. * scale));
        let step = px(size as f32 / scale);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let mut at = bounds.origin;
            while at.y < bounds.bottom() {
                while at.x < bounds.right() {
                    lay(at, tile.clone(), window);
                    at.x += step;
                }
                at = point(bounds.left(), at.y + step);
            }
        });
    };
    canvas(|_, _, _| (), lay_out).absolute().inset_0()
}

pub fn seam(radius: f32, color: Hsla) -> Div {
    div().absolute().inset(px(4.)).rounded(px(radius)).border_1().border_dashed().border_color(color)
}

pub fn sewing(part: f32, color: Hsla, holes: Hsla) -> impl IntoElement {
    let sew = move |bounds: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        const PITCH: f32 = 10.;
        let count = (f32::from(bounds.size.width) / PITCH).floor();
        let sewn = part.clamp(0., 1.) * count;
        let (top, bottom) = (bounds.top() + px(2.), bounds.bottom() - px(2.));
        let mut thread = PathBuilder::stroke(px(4.));
        for n in 0..count as usize {
            let left = bounds.left() + px(n as f32 * PITCH + 2.);
            let full = (sewn - n as f32).clamp(0., 1.);
            for at in [point(left, bottom), point(left + px(PITCH * 0.8), top)] {
                let hole = Bounds::centered_at(at, size(px(2.5), px(2.5)));
                window.paint_quad(fill(hole, holes).corner_radii(px(1.25)));
            }
            if full > 0. {
                thread.move_to(point(left, bottom));
                thread.line_to(point(left + px(PITCH * 0.8 * full), bottom + (top - bottom) * full));
            }
        }
        if sewn > 0.
            && let Ok(path) = thread.build()
        {
            window.paint_path(path, color);
        }
    };
    canvas(|_, _, _| (), sew).w_full().h(px(14.))
}
