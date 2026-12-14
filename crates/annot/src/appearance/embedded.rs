//! Fill & Sign text drawn with an embedded TrueType face (Type 0 over CIDFontType2) from the
//! company fonts when one covers the text, instead of the unembedded standard Helvetica or the
//! Type 3 outlines of the Thai path, which have no hinting. Those stay as the fallback. The face is
//! embedded by [`prepare`], which needs the document to be mutable; the drawing then only reads it.

use std::collections::HashMap;

use pdfcraft_cos::{Dict, Document, Object};
use pdfcraft_fonts::pdf::Metrics;
use pdfcraft_fonts::source_shaping;

use crate::n;

pub struct EmbeddedFace {
    name: String,
    font: Object,
    metrics: Metrics,
    bytes: &'static [u8],
    /// Codes of shaped glyphs by (cluster text, glyph id); `None` for text shown as plain codes.
    codes: Option<HashMap<(String, u32), u16>>,
}

fn arabic_or_hebrew(c: char) -> bool {
    matches!(u32::from(c), 0x0590..=0x08ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
}

/// Embed the company face for the Fill & Sign text `d`, or `None` when it keeps the old drawing
/// (not Fill & Sign text, italic, right-to-left, or no company face covers it).
pub(crate) fn prepare(doc: &mut Document, d: &Dict) -> Option<EmbeddedFace> {
    let text = d.get(b"Contents").and_then(Object::as_string)?.to_text();
    let company = company_face(doc, d, &text)?;
    embed_company(doc, company, &text)
}

/// Whether Fill & Sign text `d` with `text` is drawn from an embedded company face.
pub(crate) fn drawn_embedded(doc: &Document, d: &Dict, text: &str) -> bool {
    company_face(doc, d, text).is_some()
}

fn company_face(doc: &Document, d: &Dict, text: &str) -> Option<&'static pdfcraft_fonts::CraftFont> {
    use pdfcraft_fonts::Std14::*;
    if d.name(b"Subtype") != Some(b"FreeText") || d.name(b"IT") != Some(b"FreeTextTypeWriter") || d.contains(b"CL") {
        return None;
    }
    #[cfg(test)]
    if LEGACY.with(std::cell::Cell::get) {
        return None;
    }
    if text.trim().is_empty() || text.chars().any(arabic_or_hebrew) {
        return None;
    }
    let face = crate::text_style::text_style(d, crate::text_style::dr_face(doc, d)).face;
    let (prefer, bold) = match face {
        Helvetica => ("Arial", false),
        HelveticaBold => ("Arial", true),
        TimesRoman => ("Times New Roman", false),
        TimesBold => ("Times New Roman", true),
        Courier => ("Courier New", false),
        CourierBold => ("Courier New", true),
        _ => return None,
    };
    pdfcraft_fonts::embedding::fallback_company_font_preferring("", bold, text, Some(prefer))
}

fn embed_company(doc: &mut Document, company: &'static pdfcraft_fonts::CraftFont, text: &str) -> Option<EmbeddedFace> {
    let mut fonts = Dict::new();
    let (name, codes) = if source_shaping::required(text) {
        let mut mappings = Vec::new();
        let mut codes = HashMap::new();
        for para in text.split('\n') {
            for g in source_shaping::shape(company.bytes, para).ok()?.glyphs {
                if let std::collections::hash_map::Entry::Vacant(slot) = codes.entry((g.text.clone(), g.id.to_u32())) {
                    mappings.push((g.text, g.id));
                    slot.insert(u16::try_from(mappings.len()).ok()?);
                }
            }
        }
        (pdfcraft_fonts::embedding::embed_mapping(doc, &mut fonts, company.bytes, company.family, &mappings).ok()?, Some(codes))
    } else {
        (pdfcraft_fonts::embedding::embed(doc, &mut fonts, company.bytes, company.family).ok()?, None)
    };
    let font = fonts.get(name.as_bytes())?.clone();
    let metrics = Metrics::from_dict(doc, &doc.dict(&font)?);
    Some(EmbeddedFace { name, font, metrics, bytes: company.bytes, codes })
}

impl EmbeddedFace {
    /// The resource name the face is drawn under.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// The form's `/Font` resources.
    pub(crate) fn fonts(&self) -> Dict {
        let mut fonts = Dict::new();
        fonts.set(self.name.clone().into_bytes(), self.font.clone());
        fonts
    }

    fn plain_width(&self, text: &str) -> f64 {
        self.metrics.encode(text).map_or(0.0, |c| self.metrics.codes(&c).iter().map(|(c, _)| self.metrics.width(*c)).sum())
    }

    /// `text`'s width at `size`.
    pub(crate) fn width(&self, text: &str, size: f64) -> f64 {
        if self.codes.is_some() {
            return source_shaping::shape(self.bytes, text).map_or(0.0, |r| r.advance) * size;
        }
        self.plain_width(text) * size
    }

    /// Show `lines` down from baseline `y`, aligned by `q` within (`rect`, `pad`, `width`, `q`).
    pub(crate) fn show_lines(&self, out: &mut Vec<u8>, lines: &[String], place: ([f64; 4], f64, f64, i64), mut y: f64, size: f64) {
        let (rect, pad, width, q) = place;
        for line in lines {
            if y < rect[1] - size {
                break;
            }
            let lw = self.width(line, size);
            let x = match q {
                1 => rect[0] + pad + (width - lw) / 2.0,
                2 => rect[2] - pad - lw,
                _ => rect[0] + pad,
            };
            self.show_line(out, line, x, y, size);
            y -= size * 1.2;
        }
    }

    /// Show `line` with its baseline origin at (`x`, `y`).
    pub(crate) fn show_line(&self, out: &mut Vec<u8>, line: &str, x: f64, y: f64, size: f64) {
        let hex = |b: &[u8]| format!("<{}>", b.iter().map(|b| format!("{b:02X}")).collect::<String>());
        out.extend(format!("/{} {} Tf\n", self.name, n(size)).bytes());
        let (Some(codes), Ok(run)) = (&self.codes, source_shaping::shape(self.bytes, line)) else {
            if let Some(c) = self.metrics.encode(line) {
                out.extend(format!("1 0 0 1 {} {} Tm {} Tj\n", n(x), n(y), hex(&c)).bytes());
            }
            return;
        };
        let logical: String = line.encode_utf16().map(|u| format!("{u:04X}")).collect();
        out.extend(format!("/Span <</ActualText <FEFF{logical}>>> BDC\n").bytes());
        for g in &run.glyphs {
            if let Some(code) = codes.get(&(g.text.clone(), g.id.to_u32())) {
                let (gx, gy) = (x + g.position[0] * size, y + g.position[1] * size);
                out.extend(format!("1 0 0 1 {} {} Tm {} Tj\n", n(gx), n(gy), hex(&code.to_be_bytes())).bytes());
            }
        }
        out.extend_from_slice(b"EMC\n");
    }
}

#[cfg(test)]
thread_local! {
    static LEGACY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While the guard lives, Fill & Sign text on this thread is drawn the old way, as in a build
/// without company faces; tests of that fallback hold one.
#[cfg(test)]
pub(crate) struct LegacyText;

#[cfg(test)]
pub(crate) fn legacy_text() -> LegacyText {
    LEGACY.with(|l| l.set(true));
    LegacyText
}

#[cfg(test)]
impl Drop for LegacyText {
    fn drop(&mut self) {
        LEGACY.with(|l| l.set(false));
    }
}
