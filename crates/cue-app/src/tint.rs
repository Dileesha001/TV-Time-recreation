//! Poster dominant colour extraction clamped for WCAG AA contrast on title headers.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use cue_core::{TitleId, TitleKind};

const FOG_RGB: (u8, u8, u8) = (0xE8, 0xEE, 0xF4);
const MIN_AA_CONTRAST: f64 = 4.5;

const FALLBACK_TINTS: [(u8, u8, u8); 6] = [
    (0x1D, 0x3A, 0x57), // Deck blue
    (0x23, 0x42, 0x4E), // Deep teal
    (0x2B, 0x36, 0x54), // Slate indigo
    (0x3E, 0x30, 0x4D), // Plum harbor
    (0x46, 0x33, 0x2C), // Warm umber
    (0x25, 0x3F, 0x36), // Pine
];

/// Returns a deterministic fallback header tint matching the Harbor/Deck palette.
pub fn fallback_tint_for_id(id: TitleId) -> String {
    let offset = match id.kind {
        TitleKind::Tv => 0,
        TitleKind::Movie => 3,
    };
    let (r, g, b) = FALLBACK_TINTS[((id.tmdb_id as usize) + offset) % FALLBACK_TINTS.len()];
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn linearize_channel(c: u8) -> f64 {
    let s = f64::from(c) / 255.0;
    if s <= 0.03928 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Computes WCAG 2.1 relative luminance in `0.0..=1.0`.
pub fn relative_luminance(rgb: (u8, u8, u8)) -> f64 {
    0.2126 * linearize_channel(rgb.0)
        + 0.7152 * linearize_channel(rgb.1)
        + 0.0722 * linearize_channel(rgb.2)
}

/// Computes WCAG 2.1 contrast ratio between two sRGB colours.
pub fn contrast_ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let l1 = relative_luminance(a);
    let l2 = relative_luminance(b);
    let (bright, dark) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (bright + 0.05) / (dark + 0.05)
}

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let rf = f64::from(r) / 255.0;
    let gf = f64::from(g) / 255.0;
    let bf = f64::from(b) / 255.0;

    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) / 2.0;

    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l);
    }

    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - rf).abs() < f64::EPSILON {
        (gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }
    } else if (max - gf).abs() < f64::EPSILON {
        (bf - rf) / d + 2.0
    } else {
        (rf - gf) / d + 4.0
    };
    h /= 6.0;
    (h, s, l)
}

fn hue_to_rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 1.0 / 2.0 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    if s <= f64::EPSILON {
        let v = (l * 255.0).round().clamp(0.0, 255.0) as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let r = (hue_to_rgb(p, q, h + 1.0 / 3.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    let g = (hue_to_rgb(p, q, h) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = (hue_to_rgb(p, q, h - 1.0 / 3.0) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    (r, g, b)
}

/// Clamps an arbitrary RGB colour to a calm dark tint with >= 4.5:1 contrast against `#E8EEF4`.
pub fn clamp_tint_for_dark_header(r: u8, g: u8, b: u8) -> String {
    let (h, s, l) = rgb_to_hsl(r, g, b);
    // Keep saturation restrained so header tint never turns neon, and keep a subtle minimum lightness.
    let clamped_s = s.min(0.45);
    let mut clamped_l = l.clamp(0.14, 0.34);

    let mut rgb = hsl_to_rgb(h, clamped_s, clamped_l);
    while contrast_ratio(rgb, FOG_RGB) < MIN_AA_CONTRAST && clamped_l > 0.08 {
        clamped_l -= 0.02;
        rgb = hsl_to_rgb(h, clamped_s, clamped_l.max(0.08));
    }

    if contrast_ratio(rgb, FOG_RGB) < MIN_AA_CONTRAST {
        return "#1D3A57".to_string();
    }
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

/// Computes one dominant clamped hex colour from RGBA image bytes.
pub fn compute_tint_from_rgba(rgba: &[u8]) -> Option<String> {
    // 16 hue buckets + neutral bucket, weighted toward mid-brightness saturated pixels.
    let mut hue_weights = [0.0_f64; 16];
    let mut hue_r = [0.0_f64; 16];
    let mut hue_g = [0.0_f64; 16];
    let mut hue_b = [0.0_f64; 16];

    let mut total_weight = 0.0_f64;
    let mut total_r = 0.0_f64;
    let mut total_g = 0.0_f64;
    let mut total_b = 0.0_f64;

    for px in rgba.as_chunks::<4>().0 {
        let a = px[3];
        if a < 128 {
            continue;
        }
        let (r, g, b) = (px[0], px[1], px[2]);
        let (h, s, l) = rgb_to_hsl(r, g, b);
        let weight = 0.25 + s * (1.0 - (l - 0.5).abs() * 1.4).max(0.1);

        total_weight += weight;
        total_r += f64::from(r) * weight;
        total_g += f64::from(g) * weight;
        total_b += f64::from(b) * weight;

        if s > 0.12 {
            let bucket = ((h * 16.0).floor() as usize) % 16;
            hue_weights[bucket] += weight;
            hue_r[bucket] += f64::from(r) * weight;
            hue_g[bucket] += f64::from(g) * weight;
            hue_b[bucket] += f64::from(b) * weight;
        }
    }

    if total_weight <= f64::EPSILON {
        return None;
    }

    let best_bucket = hue_weights
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .filter(|(_, w)| **w > total_weight * 0.08)
        .map(|(idx, _)| idx);

    let (r, g, b) = match best_bucket {
        Some(idx) => {
            let w = hue_weights[idx];
            (
                (hue_r[idx] / w).round() as u8,
                (hue_g[idx] / w).round() as u8,
                (hue_b[idx] / w).round() as u8,
            )
        }
        None => (
            (total_r / total_weight).round() as u8,
            (total_g / total_weight).round() as u8,
            (total_b / total_weight).round() as u8,
        ),
    };

    Some(clamp_tint_for_dark_header(r, g, b))
}

#[cfg(target_arch = "wasm32")]
pub async fn extract_poster_tint(poster_url: &str, fallback_id: TitleId) -> String {
    match try_extract_poster_tint(poster_url).await {
        Some(tint) => tint,
        None => fallback_tint_for_id(fallback_id),
    }
}

#[cfg(target_arch = "wasm32")]
async fn try_extract_poster_tint(poster_url: &str) -> Option<String> {
    use std::cell::RefCell;
    use std::future::Future;
    use std::pin::Pin;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlImageElement};

    #[derive(Default)]
    struct ImgWaitState {
        loaded: Option<bool>,
        waker: Option<Waker>,
    }

    struct ImgFuture(Rc<RefCell<ImgWaitState>>);

    impl Future for ImgFuture {
        type Output = bool;
        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            let mut guard = self.0.borrow_mut();
            if let Some(ok) = guard.loaded {
                return Poll::Ready(ok);
            }
            guard.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }

    let document = web_sys::window()?.document()?;
    let img = HtmlImageElement::new().ok()?;
    img.set_cross_origin(Some("anonymous"));

    let state = Rc::new(RefCell::new(ImgWaitState::default()));
    let ok_state = state.clone();
    let on_load = Closure::once(move || {
        let waker = {
            let mut g = ok_state.borrow_mut();
            g.loaded = Some(true);
            g.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    });
    let err_state = state.clone();
    let on_error = Closure::once(move || {
        let waker = {
            let mut g = err_state.borrow_mut();
            g.loaded = Some(false);
            g.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    });

    img.set_onload(Some(on_load.as_ref().unchecked_ref()));
    img.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    img.set_src(poster_url);

    let loaded = ImgFuture(state).await;
    img.set_onload(None);
    img.set_onerror(None);
    drop(on_load);
    drop(on_error);

    if !loaded {
        return None;
    }

    let canvas: HtmlCanvasElement = document.create_element("canvas").ok()?.dyn_into().ok()?;
    canvas.set_width(24);
    canvas.set_height(36);
    let ctx: CanvasRenderingContext2d = canvas.get_context("2d").ok()??.dyn_into().ok()?;
    ctx.draw_image_with_html_image_element_and_dw_and_dh(&img, 0.0, 0.0, 24.0, 36.0)
        .ok()?;
    let image_data = ctx.get_image_data(0.0, 0.0, 24.0, 36.0).ok()?;
    let bytes = image_data.data();
    compute_tint_from_rgba(&bytes.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_hex_rgb(hex: &str) -> (u8, u8, u8) {
        let clean = hex.trim_start_matches('#');
        let r = u8::from_str_radix(&clean[0..2], 16).expect("r hex");
        let g = u8::from_str_radix(&clean[2..4], 16).expect("g hex");
        let b = u8::from_str_radix(&clean[4..6], 16).expect("b hex");
        (r, g, b)
    }

    #[test]
    fn clamped_tints_always_meet_aa_contrast_against_fog_text() {
        let inputs = [
            (255, 255, 255), // pure white poster
            (255, 240, 60),  // bright yellow
            (80, 255, 220),  // neon cyan
            (240, 45, 45),   // vibrant red
            (130, 130, 130), // mid gray
            (0, 0, 0),       // pure black
        ];
        for (r, g, b) in inputs {
            let hex = clamp_tint_for_dark_header(r, g, b);
            let rgb = parse_hex_rgb(&hex);
            let ratio = contrast_ratio(rgb, FOG_RGB);
            assert!(
                ratio >= MIN_AA_CONTRAST,
                "Expected >= 4.5 contrast for ({r},{g},{b}) -> {hex}, got {ratio}"
            );
        }
    }

    #[test]
    fn extracts_distinct_tints_from_different_poster_palettes() {
        let mut blue_poster = Vec::new();
        let mut amber_poster = Vec::new();
        let mut crimson_poster = Vec::new();
        for _ in 0..100 {
            blue_poster.extend_from_slice(&[20, 95, 190, 255]);
            amber_poster.extend_from_slice(&[235, 165, 40, 255]);
            crimson_poster.extend_from_slice(&[200, 45, 70, 255]);
        }

        let t1 = compute_tint_from_rgba(&blue_poster).expect("blue tint");
        let t2 = compute_tint_from_rgba(&amber_poster).expect("amber tint");
        let t3 = compute_tint_from_rgba(&crimson_poster).expect("crimson tint");
        assert_ne!(t1, t2);
        assert_ne!(t2, t3);
        assert_ne!(t1, t3);

        for hex in [&t1, &t2, &t3] {
            let ratio = contrast_ratio(parse_hex_rgb(hex), FOG_RGB);
            assert!(ratio >= MIN_AA_CONTRAST);
        }
    }
}
