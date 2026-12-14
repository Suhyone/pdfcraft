//! Add Text drawn with an embedded TrueType face (a Type 0 font over CIDFontType2) from the
//! company fonts, when one covers the text. The standard Helvetica of the old path is not embedded
//! and the Type 3 glyphs of the shaped path have no hinting, so both look different from the
//! document's own text at 7-12 pt; this path is the seamless one and they stay as the fallback.

use std::collections::HashMap;

use pdfcraft_fonts::{CraftFont, pdf::Metrics, source_shaping};

use super::draw::placed;
use super::layout::{is_arabic, is_hebrew, norm, wrapped};
use super::types::{AddedText, Family};
use super::{Dict, Document, EditError, n};

/// The company face that shows all of `t`'s text, or `None` when the item keeps the old path: an
/// italic one (no company face is italic), right-to-left text (shaped by the Arabic and Hebrew
/// path), or text no company face covers.
pub(super) fn face_for(t: &AddedText) -> Option<&'static CraftFont> {
    #[cfg(test)]
    if LEGACY.with(std::cell::Cell::get) {
        return None;
    }
    if t.italic || t.text.chars().any(|c| is_arabic(c) || is_hebrew(c)) {
        return None;
    }
    let prefer = match t.family {
        Family::Helvetica => "Arial",
        Family::Times => "Times New Roman",
        Family::Courier => "Courier New",
    };
    pdfcraft_fonts::embedding::fallback_company_font_preferring("", t.bold, &t.text, Some(prefer))
}

/// A hex string showing `codes`.
fn hex(codes: &[u8]) -> String {
    let digits: String = codes.iter().map(|b| format!("{b:02X}")).collect();
    format!("<{digits}>")
}

/// Draw `t` into `out` (inside the item's `q`) with `face`, adding its font to `fonts`. `Ok(false)`
/// when it can't be drawn that way (nothing is written then), so the caller falls back.
pub(super) fn draw(
    doc: &mut Document,
    t: &AddedText,
    face: &CraftFont,
    taken: &Dict,
    fonts: &mut Dict,
    out: &mut Vec<u8>,
) -> Result<bool, EditError> {
    let lines = wrapped(t);
    if lines.iter().any(|(_, rtl, _)| *rtl) {
        return Ok(false);
    }
    // Complex scripts (Thai marks) are shaped by the face and each glyph placed where it says.
    let shaped = lines.iter().any(|(line, ..)| source_shaping::required(line));
    // The face is embedded under a name the page doesn't use.
    let mut scratch = taken.clone();
    let mut body = Vec::new();
    let name = if shaped {
        match draw_shaped(doc, t, face, &lines, &mut scratch, &mut body) {
            Ok(name) => name,
            Err(_) => return Ok(false),
        }
    } else {
        match draw_plain(doc, t, face, &lines, &mut scratch, &mut body) {
            Some(name) => name,
            None => return Ok(false),
        }
    };
    if let Some(font) = scratch.get(name.as_bytes()) {
        fonts.set(name.into_bytes(), font.clone());
    }
    out.extend(body);
    Ok(true)
}

type Lines = [(String, bool, usize)];

/// Text with no mark placement: one `Tj` per line in the embedded face's own advances, so the
/// viewer lays it out (and hints it) as it does the document's own text.
fn draw_plain(doc: &mut Document, t: &AddedText, face: &CraftFont, lines: &Lines, fonts: &mut Dict, out: &mut Vec<u8>) -> Option<String> {
    let name = pdfcraft_fonts::embedding::embed(doc, fonts, face.bytes, face.family).ok()?;
    let font = fonts.get(name.as_bytes()).and_then(|f| doc.dict(f))?;
    let metrics = Metrics::from_dict(doc, &font);
    let r = super::layout::text_rect(t);
    let paragraphs: Vec<usize> = lines.iter().map(|(_, _, p)| *p).collect();
    out.extend(format!("BT {}\n/{name} {} Tf\n", t.fill_op(), n(t.size)).bytes());
    if t.char_spacing != 0.0 {
        out.extend(format!("{} Tc\n", n(t.char_spacing)).bytes());
    }
    for (i, (line, ..)) in lines.iter().enumerate() {
        let codes = metrics.encode(line)?;
        let advance: f64 = metrics.codes(&codes).iter().map(|(c, _)| metrics.width(*c)).sum::<f64>() * t.size;
        let w = advance + t.char_spacing * line.chars().count() as f64;
        let y = r[3] - (i as f64 * 1.2 + 0.95) * t.size;
        let (x, tw) = placed(t, r, &paragraphs, i, w, line.matches(' ').count(), false);
        // Word spacing (`Tw`) applies to the single-byte code 32 only; these codes are two bytes,
        // so a justified line gets its extra room by showing each word on its own.
        if tw == 0.0 {
            out.extend(format!("1 0 0 1 {} {} Tm {} Tj\n", n(x), n(y), hex(&codes)).bytes());
        } else {
            let mut pen = x;
            for (k, word) in line.split(' ').enumerate() {
                let c = metrics.encode(word)?;
                let ww: f64 =
                    metrics.codes(&c).iter().map(|(c, _)| metrics.width(*c)).sum::<f64>() * t.size + t.char_spacing * word.chars().count() as f64;
                if !word.is_empty() {
                    out.extend(format!("1 0 0 1 {} {} Tm {} Tj\n", n(pen), n(y), hex(&c)).bytes());
                }
                let space = metrics.encode(" ").map_or(0.0, |s| metrics.codes(&s).iter().map(|(c, _)| metrics.width(*c)).sum::<f64>() * t.size);
                pen += ww + if k + 1 < line.split(' ').count() { space + t.char_spacing + tw } else { 0.0 };
            }
        }
    }
    out.extend_from_slice(b"ET\n");
    Some(name)
}

/// Text the face shapes (Thai): every distinct glyph and the text it stands for gets a code of its
/// own in one embedded font, and each is placed where shaping put it, so marks stack on their base.
fn draw_shaped(doc: &mut Document, t: &AddedText, face: &CraftFont, lines: &Lines, fonts: &mut Dict, out: &mut Vec<u8>) -> Result<String, EditError> {
    let runs = lines.iter().map(|(line, ..)| source_shaping::shape(face.bytes, line).map_err(EditError::Invalid)).collect::<Result<Vec<_>, _>>()?;
    let mut mappings = Vec::new();
    let mut codes: HashMap<(String, u32), u16> = HashMap::new();
    for glyph in runs.iter().flat_map(|run| run.glyphs.iter()) {
        let key = (glyph.text.clone(), glyph.id.to_u32());
        if let std::collections::hash_map::Entry::Vacant(slot) = codes.entry(key) {
            mappings.push((glyph.text.clone(), glyph.id));
            slot.insert(u16::try_from(mappings.len()).map_err(|_| EditError::Invalid("shaped glyph limit".into()))?);
        }
    }
    let name = pdfcraft_fonts::embedding::embed_mapping(doc, fonts, face.bytes, face.family, &mappings).map_err(EditError::Invalid)?;
    let r = norm(super::layout::text_rect(t));
    let paragraphs: Vec<usize> = lines.iter().map(|(_, _, p)| *p).collect();
    out.extend(format!("BT {}\n/{name} {} Tf\n", t.fill_op(), n(t.size)).bytes());
    for (i, ((line, _, _), run)) in lines.iter().zip(&runs).enumerate() {
        let w = run.advance * t.size + t.char_spacing * line.chars().count() as f64;
        let y = r[3] - (i as f64 * 1.2 + 0.95) * t.size;
        let (x, tw) = placed(t, r, &paragraphs, i, w, line.matches(' ').count(), false);
        let logical: String = line.encode_utf16().map(|u| format!("{u:04X}")).collect();
        out.extend(format!("/Span <</ActualText <FEFF{logical}>>> BDC\n").bytes());
        // Spacing is added after a whole cluster, keeping marks on their base.
        let mut extra = 0.0;
        for glyph in &run.glyphs {
            let code = codes.get(&(glyph.text.clone(), glyph.id.to_u32())).copied().unwrap_or(1);
            let gx = x + glyph.position[0] * t.size + extra;
            let gy = y + glyph.position[1] * t.size;
            out.extend(format!("1 0 0 1 {} {} Tm {} Tj\n", n(gx), n(gy), hex(&code.to_be_bytes())).bytes());
            extra += t.char_spacing * glyph.text.chars().count() as f64 + tw * glyph.text.matches(' ').count() as f64;
        }
        out.extend_from_slice(b"EMC\n");
    }
    out.extend_from_slice(b"ET\n");
    Ok(name)
}

#[cfg(test)]
thread_local! {
    /// Set by [`legacy_text`]: this thread draws text the old way, as it is when no company face
    /// is built in.
    static LEGACY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While the guard lives, Add Text on this thread uses the standard font and Type 3 fallback, which
/// is what a build without the company faces does; tests of that fallback hold one.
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
