//! Edit ▸ Edit vector lines: drag a rectangle over a page to pick up the line art inside it, then
//! drag its points (and curve handles) to reshape it, or press Delete to remove the selected path.
//!
//! The paths come from `Document::vector_paths_in_region` (page user space, bottom-up). While a
//! point is dragged only the copy held here changes; releasing it commits one
//! `Edit::EditVectors`, so one Undo takes the whole drag back. After every edit, undo or redo
//! the paths are read again ([`refresh`]), so what is shown is what the page draws.

use egui::{Color32, Pos2, Rect, Shape, Stroke};
use pdfcraft_engine::{Connector, Edit, PathSeg, VectorEdits, VectorPatch, VectorPath};
use pdfcraft_render::DocInfo;

use super::vector_connector::{self as callout, Snapshot};
use crate::canvas::{DocView, PageXform};
use crate::page_cursor::Layer;
use crate::page_keys::PageKeys;
use crate::page_pointer::PagePointer;
use crate::page_router::{Hit, Owner, PagePress, VectorHandle};

/// How close (screen points) the pointer must be to pick up a point.
const GRAB: f32 = 9.0;
/// A dragged point within this many screen points of another one lands on it.
const SNAP: f32 = 6.0;
/// Points sampled along a curve to draw and to pick it.
const CURVE_STEPS: usize = 16;
/// How close (screen points) a press must be to a path to select it.
const PICK: f32 = 5.0;
/// The most paths one rectangle may pick up.
const MAX_OBJECTS: usize = 2000;
/// A click picks up the lines within this many page units of it.
const CLICK_REACH: f32 = 3.0;
const BLUE: Color32 = Color32::from_rgb(0x14, 0x73, 0xE6);
const HANDLES: [(i8, i8); 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];

/// The paths picked up on one page, and the point being dragged.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorEditState {
    pub page: usize,
    /// The rectangle that was dragged, `[x0, y0, x1, y1]` in page user space.
    pub region: [f64; 4],
    pub paths: Vec<VectorPath>,
    /// The document's edit generation these paths were read at.
    pub generation: u64,
    /// The selected path (an index into `paths`).
    pub selected: Option<usize>,
    /// The point being dragged: path index, segment index and which of its points.
    pub(crate) grab: Option<(usize, usize, VectorHandle)>,
    /// The callouts among `paths`: a leader line with its frame and arrowhead.
    pub connectors: Vec<Connector>,
    /// The paths of the callout being dragged, as they were when the drag began.
    pub(crate) snapshot: Snapshot,
    /// The body being dragged, and where in the page the drag began.
    pub(crate) body: Option<BodyGrab>,
    /// The 8-handle resize currently being dragged.
    pub(crate) resize: Option<ResizeGrab>,
    /// True when picked up by a single click (hides the small capture region box).
    pub from_click: bool,
}

/// A body held by the pointer: `Some(i)` for one path, `None` for the group box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BodyGrab {
    pub path: Option<usize>,
    pub origin: [f64; 2],
}

/// An 8-handle resize drag on a selected path (`Some(i)`) or the group box (`None`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ResizeGrab {
    pub path: Option<usize>,
    pub ux: i8,
    pub uy: i8,
    pub bbox: [f64; 4],
}

impl VectorEditState {
    pub fn new(page: usize, region: [f64; 4], paths: Vec<VectorPath>, generation: u64) -> Self {
        let connectors = pdfcraft_engine::connectors(&paths);
        Self { page, region, paths, generation, selected: None, grab: None, connectors, snapshot: Vec::new(), body: None, resize: None, from_click: false }
    }

    /// The callout whose leader is picked-up path `index`.
    fn connector_of_leader(&self, index: usize) -> Option<&Connector> {
        self.connectors.iter().find(|c| c.leader == index)
    }

    /// The callout whose arrowhead includes picked-up path `index`.
    fn connector_of_head(&self, index: usize) -> Option<&Connector> {
        self.connectors.iter().find(|c| c.heads.contains(&index))
    }

    /// The callouts that hang on the frame `index`.
    fn connectors_on(&self, frame: usize) -> Vec<Connector> {
        self.connectors.iter().filter(|c| c.frame == Some(frame)).cloned().collect()
    }
}

/// The point of a segment a handle names.
fn point_of(seg: &PathSeg, handle: VectorHandle) -> Option<[f64; 2]> {
    match (seg, handle) {
        (PathSeg::MoveTo(p) | PathSeg::LineTo(p), VectorHandle::Endpoint) => Some(*p),
        (PathSeg::CurveTo(_, _, p), VectorHandle::Endpoint) => Some(*p),
        (PathSeg::CurveTo(a, _, _), VectorHandle::Ctrl1) => Some(*a),
        (PathSeg::CurveTo(_, b, _), VectorHandle::Ctrl2) => Some(*b),
        _ => None,
    }
}

fn set_point(seg: &mut PathSeg, handle: VectorHandle, to: [f64; 2]) {
    match (seg, handle) {
        (PathSeg::MoveTo(p) | PathSeg::LineTo(p), VectorHandle::Endpoint) => *p = to,
        (PathSeg::CurveTo(_, _, p), VectorHandle::Endpoint) => *p = to,
        (PathSeg::CurveTo(a, _, _), VectorHandle::Ctrl1) => *a = to,
        (PathSeg::CurveTo(_, b, _), VectorHandle::Ctrl2) => *b = to,
        _ => {}
    }
}

/// Every draggable point of a path: (segment, which point, where).
fn handles(path: &VectorPath) -> Vec<(usize, VectorHandle, [f64; 2])> {
    let mut out = Vec::new();
    for (i, seg) in path.segments.iter().enumerate() {
        for h in [VectorHandle::Ctrl1, VectorHandle::Ctrl2, VectorHandle::Endpoint] {
            if let Some(p) = point_of(seg, h) {
                out.push((i, h, p));
            }
        }
    }
    out
}

fn to_screen(xf: &PageXform, info: &DocInfo, page: usize, p: [f64; 2]) -> Pos2 {
    crate::edit_text_ui::user_to_screen(xf, info, page, p[0], p[1])
}

fn to_user(xf: &PageXform, info: &DocInfo, page: usize, at: Pos2) -> Option<[f64; 2]> {
    let (vx, vy) = xf.screen_to_view(at);
    let u = info.pages.get(page)?.view_to_user(vx, vy);
    let p = [f64::from(u[0]), f64::from(u[1])];
    (p[0].is_finite() && p[1].is_finite()).then_some(p)
}

/// The path drawn as screen points: curves sampled.
fn outline(xf: &PageXform, info: &DocInfo, page: usize, path: &VectorPath) -> Vec<Vec<Pos2>> {
    let mut runs: Vec<Vec<Pos2>> = Vec::new();
    let mut cur: Option<[f64; 2]> = None;
    let mut start: Option<[f64; 2]> = None;
    for seg in &path.segments {
        match seg {
            PathSeg::MoveTo(p) => {
                runs.push(vec![to_screen(xf, info, page, *p)]);
                cur = Some(*p);
                start = Some(*p);
            }
            PathSeg::LineTo(p) => {
                if let Some(run) = runs.last_mut() {
                    run.push(to_screen(xf, info, page, *p));
                }
                cur = Some(*p);
            }
            PathSeg::CurveTo(a, b, c) => {
                if let (Some(run), Some(p0)) = (runs.last_mut(), cur) {
                    for i in 1..=CURVE_STEPS {
                        let t = i as f64 / CURVE_STEPS as f64;
                        let u = 1.0 - t;
                        let f = |k: usize| u * u * u * p0[k] + 3.0 * u * u * t * a[k] + 3.0 * u * t * t * b[k] + t * t * t * c[k];
                        run.push(to_screen(xf, info, page, [f(0), f(1)]));
                    }
                }
                cur = Some(*c);
            }
            PathSeg::Close => {
                if let (Some(run), Some(s)) = (runs.last_mut(), start) {
                    run.push(to_screen(xf, info, page, s));
                }
                cur = start;
            }
        }
    }
    runs
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 <= f32::EPSILON {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn handle_pos(r: Rect, (hx, hy): (i8, i8)) -> Pos2 {
    let x = match hx {
        -1 => r.left(),
        0 => r.center().x,
        _ => r.right(),
    };
    let y = match hy {
        -1 => r.top(),
        0 => r.center().y,
        _ => r.bottom(),
    };
    Pos2::new(x, y)
}

fn resize_cursor(hx: i8, hy: i8) -> egui::CursorIcon {
    match (hx, hy) {
        (0, _) => egui::CursorIcon::ResizeVertical,
        (_, 0) => egui::CursorIcon::ResizeHorizontal,
        (-1, -1) | (1, 1) => egui::CursorIcon::ResizeNwSe,
        _ => egui::CursorIcon::ResizeNeSw,
    }
}

fn path_bbox(path: &VectorPath) -> Option<[f64; 4]> {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut any = false;
    let mut add = |p: [f64; 2]| {
        any = true;
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    };
    for s in &path.segments {
        match s {
            PathSeg::MoveTo(p) | PathSeg::LineTo(p) => add(*p),
            PathSeg::CurveTo(a, c, d) => {
                add(*a);
                add(*c);
                add(*d);
            }
            PathSeg::Close => {}
        }
    }
    any.then_some(b)
}

fn group_bbox(paths: &[VectorPath]) -> Option<[f64; 4]> {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut any = false;
    for p in paths {
        if let Some(pb) = path_bbox(p) {
            any = true;
            b = [b[0].min(pb[0]), b[1].min(pb[1]), b[2].max(pb[2]), b[3].max(pb[3])];
        }
    }
    any.then_some(b)
}

fn has_resize_box(state: &VectorEditState) -> bool {
    state.selected.is_some_and(|i| i < state.paths.len()) || (state.selected.is_none() && state.paths.len() > 1)
}

fn active_bbox(state: &VectorEditState) -> Option<(Option<usize>, [f64; 4])> {
    if let Some(pi) = state.selected {
        Some((Some(pi), state.paths.get(pi).and_then(path_bbox)?))
    } else if state.paths.len() > 1 {
        Some((None, group_bbox(&state.paths)?))
    } else {
        None
    }
}

/// Returns `(anchor, sx, sy)` in user space for an 8-handle drag (`hx, hy` in `-1..=1`).
/// Corners scale proportionally unless `shift` is held; side midpoints stretch a single axis.
fn resize_factors_8(bbox: [f64; 4], hx: i8, hy: i8, cur: [f64; 2], shift: bool) -> ([f64; 2], f64, f64) {
    let anchor = [
        if hx < 0 { bbox[2] } else if hx > 0 { bbox[0] } else { (bbox[0] + bbox[2]) * 0.5 },
        if hy < 0 { bbox[3] } else if hy > 0 { bbox[1] } else { (bbox[1] + bbox[3]) * 0.5 },
    ];
    let orig_dx = if hx < 0 { bbox[0] - bbox[2] } else if hx > 0 { bbox[2] - bbox[0] } else { 0.0 };
    let orig_dy = if hy < 0 { bbox[1] - bbox[3] } else if hy > 0 { bbox[3] - bbox[1] } else { 0.0 };
    let rx = if hx != 0 && orig_dx.abs() > 1e-6 { ((cur[0] - anchor[0]) / orig_dx).max(0.02) } else { 1.0 };
    let ry = if hy != 0 && orig_dy.abs() > 1e-6 { ((cur[1] - anchor[1]) / orig_dy).max(0.02) } else { 1.0 };
    if hx != 0 && hy != 0 && !shift {
        let s = rx.max(ry);
        (anchor, s, s)
    } else {
        (anchor, rx, ry)
    }
}

fn map_segments(segments: &[PathSeg], f: impl Fn([f64; 2]) -> [f64; 2]) -> Vec<PathSeg> {
    segments
        .iter()
        .map(|s| match s {
            PathSeg::MoveTo(p) => PathSeg::MoveTo(f(*p)),
            PathSeg::LineTo(p) => PathSeg::LineTo(f(*p)),
            PathSeg::CurveTo(a, b, c) => PathSeg::CurveTo(f(*a), f(*b), f(*c)),
            PathSeg::Close => PathSeg::Close,
        })
        .collect()
}

/// The point of the picked-up paths under `p` on `page`: the hit test of this tool, for the
/// cursor and for the press. Priority: 8 resize handles -> `VectorNode` -> `VectorBody`.
pub(crate) fn hit(xf: &PageXform, info: &DocInfo, page: usize, view: &DocView, p: Pos2) -> Option<Hit> {
    let state = view.vector_edit.as_ref().filter(|s| s.page == page)?;
    if !xf.rect.contains(p) {
        return None;
    }
    let mut best: Option<(f32, usize, usize, VectorHandle)> = None;
    for (pi, path) in state.paths.iter().enumerate() {
        let bonus = if state.selected == Some(pi) { 0.5 } else { 0.0 };
        for (si, h, pt) in handles(path) {
            let d = to_screen(xf, info, page, pt).distance(p);
            if d <= GRAB && best.is_none_or(|b| d - bonus < b.0) {
                best = Some((d - bonus, pi, si, h));
            }
        }
    }
    // The arrowhead of a callout: drag it and the leader's end goes with it. It comes before the end
    // points of other lines that happen to finish at the tip, but not before the end points of the
    // selected line or of a leader, which are the arrowhead's own handles.
    let own_node = best.is_some_and(|(_, bp, _, _)| state.selected == Some(bp) || state.connector_of_leader(bp).is_some());
    if !own_node {
        for hi in state.connectors.iter().flat_map(|c| c.heads.iter().copied()) {
            let Some(head) = state.paths.get(hi) else { continue };
            let runs = outline(xf, info, page, head);
            let near_head = runs.iter().flat_map(|run| run.windows(2).map(|w| distance_to_segment(p, w[0], w[1]))).fold(f32::INFINITY, f32::min) <= PICK;
            if near_head || runs.iter().any(|run| inside_polygon(run, p)) {
                return Some(Hit::new(Owner::VectorBody { path: Some(hi) }, Layer::Handle, egui::CursorIcon::Move));
            }
        }
    }
    // WHY: open-path endpoints coincide with 8-handle resize corners on lines/arrows; let users grab endpoints first.
    if let Some((_, path, seg, handle)) = best
        && state.paths.get(path).is_some_and(|vp| !vp.closed && !matches!(vp.segments.last(), Some(PathSeg::Close)))
    {
        return Some(Hit::new(Owner::VectorNode { path, seg, handle }, Layer::Handle, egui::CursorIcon::Grab));
    }
    if has_resize_box(state)
        && let Some((target, bbox)) = active_bbox(state)
    {
        let rect = Rect::from_two_pos(to_screen(xf, info, page, [bbox[0], bbox[1]]), to_screen(xf, info, page, [bbox[2], bbox[3]]));
        for (hx, hy) in HANDLES {
            if handle_pos(rect, (hx, hy)).distance(p) <= GRAB {
                return Some(Hit::new(Owner::VectorResize { path: target, hx, hy }, Layer::Handle, resize_cursor(hx, hy)));
            }
        }
    }
    if let Some((_, path, seg, handle)) = best {
        return Some(Hit::new(Owner::VectorNode { path, seg, handle }, Layer::Handle, egui::CursorIcon::Grab));
    }
    // The middle of a piece of the selected leader line: the handle that makes a corner.
    if let Some(pi) = state.selected.filter(|i| state.connector_of_leader(*i).is_some())
        && let Some(path) = state.paths.get(pi)
    {
        for (seg, mid) in mid_points(path) {
            if to_screen(xf, info, page, mid).distance(p) <= GRAB {
                return Some(Hit::new(Owner::VectorNode { path: pi, seg, handle: VectorHandle::Mid }, Layer::Handle, egui::CursorIcon::Grab));
            }
        }
    }
    // The frame of a callout: its edge, or anywhere inside it.
    for fi in state.connectors.iter().filter_map(|c| c.frame) {
        let Some(frame) = state.paths.get(fi) else { continue };
        let runs = outline(xf, info, page, frame);
        let on_edge = runs.iter().flat_map(|run| run.windows(2).map(|w| distance_to_segment(p, w[0], w[1]))).fold(f32::INFINITY, f32::min) <= PICK;
        if on_edge || runs.iter().any(|run| inside_polygon(run, p)) {
            return Some(Hit::new(Owner::VectorBody { path: Some(fi) }, Layer::Handle, egui::CursorIcon::Move));
        }
    }
    // Selected shape body.
    if let Some(pi) = state.selected
        && let Some(path) = state.paths.get(pi)
    {
        let runs = outline(xf, info, page, path);
        let on_edge = runs.iter().flat_map(|run| run.windows(2).map(|w| distance_to_segment(p, w[0], w[1]))).fold(f32::INFINITY, f32::min) <= PICK;
        if on_edge || runs.iter().any(|run| inside_polygon(run, p)) {
            return Some(Hit::new(Owner::VectorBody { path: Some(pi) }, Layer::Handle, egui::CursorIcon::Move));
        }
    }
    // Group box when unselected and multiple paths are picked up.
    if state.selected.is_none()
        && state.paths.len() > 1
        && let Some(bbox) = group_bbox(&state.paths)
    {
        let rect = Rect::from_two_pos(to_screen(xf, info, page, [bbox[0], bbox[1]]), to_screen(xf, info, page, [bbox[2], bbox[3]]));
        if rect.expand(PICK).contains(p) {
            return Some(Hit::new(Owner::VectorBody { path: None }, Layer::Handle, egui::CursorIcon::Move));
        }
    }
    None
}

/// The middle of each straight piece of a path: (the segment that ends the piece, where its middle is).
fn mid_points(path: &VectorPath) -> Vec<(usize, [f64; 2])> {
    let mut out = Vec::new();
    for k in 1..path.segments.len() {
        let (Some(PathSeg::LineTo(end)), Some(PathSeg::MoveTo(start) | PathSeg::LineTo(start))) = (path.segments.get(k), path.segments.get(k - 1))
        else {
            continue;
        };
        out.push((k, [(start[0] + end[0]) / 2.0, (start[1] + end[1]) / 2.0]));
    }
    out
}

/// Whether `p` is inside the polygon `run` (even-odd rule).
fn inside_polygon(run: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    let mut j = run.len().wrapping_sub(1);
    for i in 0..run.len() {
        let (a, b) = (run[i], run[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The path nearest to `p` within [`PICK`] screen points, to select it by a click.
fn path_at(xf: &PageXform, info: &DocInfo, page: usize, state: &VectorEditState, p: Pos2) -> Option<usize> {
    state
        .paths
        .iter()
        .enumerate()
        .filter_map(|(i, path)| {
            let d = outline(xf, info, page, path)
                .iter()
                .flat_map(|run| run.windows(2).map(|w| distance_to_segment(p, w[0], w[1])))
                .fold(f32::INFINITY, f32::min);
            (d <= PICK).then_some((i, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Pull `to` onto 0°, 45° or 90° from `from` (Shift).
fn snap_angle(from: [f64; 2], to: [f64; 2]) -> [f64; 2] {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let len = dx.hypot(dy);
    if len <= f64::EPSILON {
        return to;
    }
    let step = std::f64::consts::FRAC_PI_4;
    let angle = (dy.atan2(dx) / step).round() * step;
    [from[0] + len * angle.cos(), from[1] + len * angle.sin()]
}

/// The page being worked on: where it is on screen, what is known of it, and its index.
#[derive(Clone, Copy)]
pub(crate) struct PageRef<'a> {
    pub xf: &'a PageXform,
    pub info: &'a DocInfo,
    pub page: usize,
}

/// Start the drag a press began: a point of a path, a new corner on a leader line, or a callout's frame.
fn begin_drag(state: &mut VectorEditState, owner: Owner, xf: &PageXform, info: &DocInfo, page: usize, at: Option<[f64; 2]>) {
    match owner {
        Owner::VectorNode { path, seg, handle } => {
            state.selected = Some(path);
            state.snapshot = state.connector_of_leader(path).cloned().map(|c| callout::snapshot(&state.paths, &[c], false)).unwrap_or_default();
            let mut handle = handle;
            if handle == VectorHandle::Mid {
                // The new corner is a sharp vertex in the middle of the piece; it is then dragged like any point.
                if state.paths.get_mut(path).and_then(|p| callout::insert_corner(p, seg)).is_none() {
                    state.snapshot.clear();
                    return;
                }
                handle = VectorHandle::Endpoint;
            }
            state.grab = Some((path, seg, handle));
        }
        Owner::VectorBody { path } => {
            if let Some(origin) = at {
                if let Some(pi) = path {
                    state.selected = Some(pi);
                    let conns = state.connectors_on(pi);
                    state.snapshot = if let Some(c) = state.connector_of_head(pi).cloned() {
                        callout::snapshot(&state.paths, &[c], false)
                    } else if conns.is_empty() {
                        state.paths.get(pi).map(|p| vec![(pi, p.clone())]).unwrap_or_default()
                    } else {
                        callout::snapshot(&state.paths, &conns, true)
                    };
                } else {
                    state.snapshot = state.paths.iter().enumerate().map(|(i, p)| (i, p.clone())).collect();
                }
                state.body = Some(BodyGrab { path, origin });
            }
        }
        Owner::VectorResize { path, hx, hy } => {
            let Some((_, bbox)) = active_bbox(state) else { return };
            let rect = Rect::from_two_pos(to_screen(xf, info, page, [bbox[0], bbox[1]]), to_screen(xf, info, page, [bbox[2], bbox[3]]));
            let Some(hp) = to_user(xf, info, page, handle_pos(rect, (hx, hy))) else { return };
            let (cx, cy) = ((bbox[0] + bbox[2]) * 0.5, (bbox[1] + bbox[3]) * 0.5);
            let eps = 1e-4;
            let ux = if (hp[0] - cx).abs() <= eps { 0 } else if hp[0] < cx { -1 } else { 1 };
            let uy = if (hp[1] - cy).abs() <= eps { 0 } else if hp[1] < cy { -1 } else { 1 };
            state.snapshot = match path {
                Some(pi) => state.paths.get(pi).map(|p| vec![(pi, p.clone())]).unwrap_or_default(),
                None => state.paths.iter().enumerate().map(|(i, p)| (i, p.clone())).collect(),
            };
            state.resize = Some(ResizeGrab { path, ux, uy, bbox });
        }
        _ => {}
    }
}

/// Dragging: a point's own press ([`hit`]) picks it up; a click on a path selects it; a triple
/// click on a bent callout takes its bends out. A press nobody holds is the region marquee's
/// (`zoom_snap::page_input`).
pub(crate) fn page_input(resp: &egui::Response, ptr: &PagePointer, at: PageRef<'_>, view: &mut DocView, allowed: bool, press: PagePress) {
    let PageRef { xf, info, page } = at;
    let pointer = ptr.pos;
    if !allowed {
        if pointer.is_some_and(|p| xf.rect.contains(p)) {
            view.cursor.claim(Layer::ToolArea, egui::CursorIcon::NotAllowed);
        }
        return;
    }
    if ptr.drag_started
        && let PagePress::Mine(owner) = press
        && let Some(state) = view.vector_edit.as_mut().filter(|s| s.page == page)
    {
        begin_drag(state, owner, xf, info, page, ptr.origin.or(pointer).and_then(|p| to_user(xf, info, page, p)));
    }
    // A click on a path (not on one of its points) selects it, on nothing clears the selection.
    if resp.clicked()
        && let Some(p) = ptr.released.filter(|p| xf.rect.contains(*p))
        && let Some(state) = view.vector_edit.as_mut().filter(|s| s.page == page)
    {
        match press {
            PagePress::Free => state.selected = path_at(xf, info, page, state, p),
            PagePress::Mine(Owner::VectorBody { path }) => state.selected = path.or_else(|| path_at(xf, info, page, state, p)),
            PagePress::Mine(_) | PagePress::Elsewhere => {}
        }
    }
    // Double click on an interior bend point: remove that bend vertex.
    if resp.double_clicked()
        && let PagePress::Mine(Owner::VectorNode { path: pi, seg, handle: VectorHandle::Endpoint }) = press
        && let Some(state) = view.vector_edit.as_mut().filter(|s| s.page == page)
    {
        let conn = state.connector_of_leader(pi).cloned();
        state.snapshot = match &conn {
            Some(c) => callout::snapshot(&state.paths, std::slice::from_ref(c), false),
            None => state.paths.get(pi).map(|p| vec![(pi, p.clone())]).unwrap_or_default(),
        };
        if state.paths.get_mut(pi).is_some_and(|p| callout::remove_corner(p, seg)) {
            if let Some(c) = conn.as_ref() {
                callout::follow_head(&mut state.paths, &state.snapshot, c);
            }
            let patches = callout::patches(&state.paths, &state.snapshot);
            state.grab = None;
            state.snapshot.clear();
            if !patches.is_empty() {
                view.pending_edit = Some(Edit::EditVectors { page, edits: VectorEdits { patches, ..Default::default() } });
            }
            return;
        }
        state.snapshot.clear();
    }
    // Triple click on a bent callout: back to a straight line.
    if resp.triple_clicked()
        && press == PagePress::Free
        && let Some(state) = view.vector_edit.as_mut().filter(|s| s.page == page)
        && state.grab.is_none()
        && let Some(c) = state.selected.and_then(|i| state.connector_of_leader(i)).cloned()
        && callout::is_bent(&state.paths, &c)
    {
        state.snapshot = callout::snapshot(&state.paths, std::slice::from_ref(&c), false);
        callout::straighten(&mut state.paths, &state.snapshot, &c);
        let patches = callout::patches(&state.paths, &state.snapshot);
        state.snapshot.clear();
        view.pending_edit = Some(Edit::EditVectors { page, edits: VectorEdits { patches, ..Default::default() } });
    }
    let Some(state) = view.vector_edit.as_mut().filter(|s| s.page == page) else { return };
    let mut commit: Option<Vec<VectorPatch>> = None;
    if let Some(resize) = state.resize {
        view.cursor.claim(Layer::Drag, egui::CursorIcon::Grabbing);
        if let Some(cur) = pointer.and_then(|at| to_user(xf, info, page, at)) {
            let (anchor, sx, sy) = resize_factors_8(resize.bbox, resize.ux, resize.uy, cur, ptr.modifiers.shift);
            for (i, orig) in &state.snapshot {
                if let Some(p) = state.paths.get_mut(*i) {
                    p.segments = map_segments(&orig.segments, |q| [anchor[0] + (q[0] - anchor[0]) * sx, anchor[1] + (q[1] - anchor[1]) * sy]);
                }
            }
        }
        if resp.drag_stopped() || !ptr.primary_down {
            state.resize = None;
            commit = Some(callout::patches(&state.paths, &state.snapshot));
            state.snapshot.clear();
        }
    } else if let Some(body) = state.body {
        view.cursor.claim(Layer::Drag, egui::CursorIcon::Move);
        if let Some(cur) = pointer.and_then(|at| to_user(xf, info, page, at)) {
            move_body(state, body.path, [cur[0] - body.origin[0], cur[1] - body.origin[1]]);
        }
        if resp.drag_stopped() || !ptr.primary_down {
            state.body = None;
            commit = Some(callout::patches(&state.paths, &state.snapshot));
            state.snapshot.clear();
        }
    } else if let Some((pi, si, handle)) = state.grab {
        view.cursor.claim(Layer::Drag, egui::CursorIcon::Grabbing);
        if let Some(at) = pointer
            && let Some(mut target) = to_user(xf, info, page, at)
        {
            let shift = ptr.modifiers.shift;
            // Endpoint snapping to another point of the picked-up paths within a few screen points.
            let snapped = state
                .paths
                .iter()
                .enumerate()
                .flat_map(|(i, p)| handles(p).into_iter().filter(move |(s, h, _)| !(i == pi && *s == si && *h == handle)).map(|(_, _, pt)| pt))
                .map(|pt| (to_screen(xf, info, page, pt).distance(at), pt))
                .filter(|(d, _)| *d <= SNAP)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, pt)| pt);
            if let Some(pt) = snapped {
                target = pt;
            } else if shift && let Some(path) = state.paths.get(pi) {
                // From the neighbouring point: the one before in the path, else the one after.
                if let Some(from) = neighbour_endpoint(path, si) {
                    target = snap_angle(from, target);
                }
            }
            if let Some(seg) = state.paths.get_mut(pi).and_then(|p| p.segments.get_mut(si)) {
                set_point(seg, handle, target);
            }
            // The arrowhead of a callout follows its leader's head end.
            if let Some(c) = state.connector_of_leader(pi).cloned() {
                callout::follow_head(&mut state.paths, &state.snapshot, &c);
            }
        }
        if resp.drag_stopped() || !ptr.primary_down {
            state.grab = None;
            commit = Some(if state.snapshot.is_empty() {
                state
                    .paths
                    .get(pi)
                    .map(|path| vec![VectorPatch { id: path.id, segments: path.segments.clone(), stroke_width: None, color: None }])
                    .unwrap_or_default()
            } else {
                callout::patches(&state.paths, &state.snapshot)
            });
            state.snapshot.clear();
        }
    }
    if let Some(patches) = commit.filter(|p| !p.is_empty()) {
        view.pending_edit = Some(Edit::EditVectors { page, edits: VectorEdits { patches, ..Default::default() } });
    }
}

/// Carry the body held by the pointer `delta` from where the drag began: an arrowhead takes its
/// leader's end with it, a frame its callouts, anything else just moves.
fn move_body(state: &mut VectorEditState, path: Option<usize>, delta: [f64; 2]) {
    if let Some(c) = path.and_then(|pi| state.connector_of_head(pi)).cloned() {
        callout::move_head(&mut state.paths, &state.snapshot, &c, delta);
        return;
    }
    let conns = path.map(|pi| state.connectors_on(pi)).unwrap_or_default();
    if conns.is_empty() {
        for (i, orig) in &state.snapshot {
            if let Some(p) = state.paths.get_mut(*i) {
                p.segments = map_segments(&orig.segments, |q| [q[0] + delta[0], q[1] + delta[1]]);
            }
        }
    } else {
        for c in conns {
            callout::move_frame(&mut state.paths, &state.snapshot, &c, delta);
        }
    }
}

fn neighbour_endpoint(path: &VectorPath, si: usize) -> Option<[f64; 2]> {
    si.checked_sub(1)
        .and_then(|j| path.segments.get(j))
        .and_then(|s| point_of(s, VectorHandle::Endpoint))
        .or_else(|| path.segments.get(si + 1).and_then(|s| point_of(s, VectorHandle::Endpoint)))
}

fn paint_angle_badge(painter: &egui::Painter, at: Pos2, from: [f64; 2], to: [f64; 2]) {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    if dx.hypot(dy) <= 1e-6 {
        return;
    }
    let raw_deg = dy.atan2(dx).to_degrees();
    let deg = if raw_deg.abs() < 0.05 { 0.0 } else { raw_deg };
    let text = format!("{deg:.1}°");
    let galley = painter.layout_no_wrap(text, crate::theme::regular(11.0), Color32::WHITE);
    let pos = at + egui::vec2(10.0, -galley.size().y - 8.0);
    let bg = Rect::from_min_size(pos, galley.size()).expand2(egui::vec2(5.0, 2.0));
    painter.rect_filled(bg, 3.0, Color32::from_black_alpha(200));
    painter.galley(pos, galley, Color32::WHITE);
}

/// The region rectangle, every picked-up path and its points; the selected path is bold, its curve
/// handles joined to their end points by dashed tangents.
pub(crate) fn paint(painter: &egui::Painter, xf: &PageXform, info: &DocInfo, page: usize, view: &DocView) {
    let Some(state) = view.vector_edit.as_ref().filter(|s| s.page == page) else { return };
    if !state.from_click {
        let (a, b) = (to_screen(xf, info, page, [state.region[0], state.region[1]]), to_screen(xf, info, page, [state.region[2], state.region[3]]));
        let region = Rect::from_two_pos(a, b);
        painter.extend(Shape::dashed_line(
            &[region.left_top(), region.right_top(), region.right_bottom(), region.left_bottom(), region.left_top()],
            Stroke::new(1.0, BLUE),
            5.0,
            4.0,
        ));
    }
    for (pi, path) in state.paths.iter().enumerate() {
        let selected = state.selected == Some(pi);
        let stroke = Stroke::new(if selected { 2.5 } else { 1.5 }, if selected { BLUE } else { BLUE.gamma_multiply(0.6) });
        for run in outline(xf, info, page, path) {
            painter.add(Shape::line(run, stroke));
        }
        if selected && state.connector_of_leader(pi).is_some() {
            // The translucent middle of each piece: drag it to make a corner.
            for (_, mid) in mid_points(path) {
                painter.circle(to_screen(xf, info, page, mid), 5.0, BLUE.gamma_multiply(0.3), Stroke::new(1.0, BLUE.gamma_multiply(0.6)));
            }
        }
        for (si, h, p) in handles(path) {
            let at = to_screen(xf, info, page, p);
            match h {
                VectorHandle::Endpoint => {
                    painter.rect_filled(Rect::from_center_size(at, egui::vec2(7.0, 7.0)), 0.0, BLUE);
                }
                VectorHandle::Mid => {}
                VectorHandle::Ctrl1 | VectorHandle::Ctrl2 => {
                    if selected {
                        // The tangent runs to the end point this handle belongs to.
                        let anchor = if h == VectorHandle::Ctrl1 {
                            si.checked_sub(1).and_then(|j| path.segments.get(j)).and_then(|s| point_of(s, VectorHandle::Endpoint))
                        } else {
                            path.segments.get(si).and_then(|s| point_of(s, VectorHandle::Endpoint))
                        };
                        if let Some(anchor) = anchor {
                            painter.extend(Shape::dashed_line(&[to_screen(xf, info, page, anchor), at], Stroke::new(1.0, BLUE), 3.0, 3.0));
                        }
                    }
                    painter.circle(at, 4.0, Color32::WHITE, Stroke::new(1.5, BLUE));
                }
            }
        }
    }
    if has_resize_box(state)
        && let Some((_, bbox)) = active_bbox(state)
    {
        let r = Rect::from_two_pos(to_screen(xf, info, page, [bbox[0], bbox[1]]), to_screen(xf, info, page, [bbox[2], bbox[3]]));
        painter.extend(Shape::dashed_line(
            &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()],
            Stroke::new(1.0, BLUE),
            4.0,
            3.0,
        ));
        for h in HANDLES {
            let sq = Rect::from_center_size(handle_pos(r, h), egui::vec2(6.0, 6.0));
            painter.rect_filled(sq, 0.0, Color32::WHITE);
            painter.rect_stroke(sq, 0.0, Stroke::new(1.2, BLUE), egui::StrokeKind::Middle);
        }
    }
    if let Some((pi, si, VectorHandle::Endpoint)) = state.grab
        && let Some(path) = state.paths.get(pi)
        && let Some(to) = path.segments.get(si).and_then(|s| point_of(s, VectorHandle::Endpoint))
        && let Some(from) = neighbour_endpoint(path, si)
    {
        paint_angle_badge(painter, to_screen(xf, info, page, to), from, to);
    }
}

/// Delete removes the selected path, Escape puts the picked-up paths away. Keys come through
/// [`PageKeys`], so they are not read while something covers the pages.
pub(crate) fn keys(ctx: &egui::Context, keys: PageKeys, view: &mut DocView) {
    use egui::Key;
    let Some(state) = view.vector_edit.as_mut() else { return };
    if keys.take(ctx, Key::Escape) {
        view.vector_edit = None;
        return;
    }
    let delete = keys.take(ctx, Key::Delete) | keys.take(ctx, Key::Backspace);
    if delete
        && state.grab.is_none()
        && let Some(path) = state.selected.and_then(|i| state.paths.get(i))
    {
        let edits = VectorEdits { deleted: vec![path.id], ..Default::default() };
        view.pending_edit = Some(Edit::EditVectors { page: state.page, edits });
        state.selected = None;
    }
}

/// Read the paths again when the document changed under them (an edit, an undo or a redo), and
/// drop the selection that no longer exists. `read` is the document's answer for `page`/`region`.
pub(crate) fn refresh(view: &mut DocView, generation: u64, read: impl FnOnce(usize, [f64; 4]) -> Option<Vec<VectorPath>>) {
    let Some(state) = view.vector_edit.as_mut() else { return };
    if state.generation == generation || state.grab.is_some() || state.body.is_some() || state.resize.is_some() {
        return;
    }
    let selected_id = state.selected.and_then(|i| state.paths.get(i)).map(|p| p.id);
    if let Some(paths) = read(state.page, state.region) {
        state.selected = selected_id.and_then(|id| paths.iter().position(|p| p.id == id));
        state.connectors = pdfcraft_engine::connectors(&paths);
        state.paths = paths;
    }
    state.generation = generation;
}

fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

impl crate::PdfCraftApp {
    /// A rectangle dragged with the vector tool: pick up the line art inside it, or click to
    /// pick/deselect without Esc.
    pub(crate) fn finish_vector_region(&mut self, index: usize, done: crate::zoom_snap::Marquee) {
        let (page, _, v) = done;
        let click = v[2] - v[0] < 2.0 || v[3] - v[1] < 2.0;
        let Some(view) = self.views.get(index) else { return };
        let id = view.id;
        let (region, read, generation) = {
            let Some(doc) = self.session.get(id).filter(|d| d.allows_modification()) else { return };
            let Some(info) = doc.info.pages.get(page) else { return };
            let v = if click {
                let (cx, cy) = ((v[0] + v[2]) / 2.0, (v[1] + v[3]) / 2.0);
                [cx - CLICK_REACH, cy - CLICK_REACH, cx + CLICK_REACH, cy + CLICK_REACH]
            } else {
                v
            };
            let (a, b) = (info.view_to_user(v[0], v[1]), info.view_to_user(v[2], v[3]));
            let region = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])].map(f64::from);
            if click
                && let Some(s) = view.vector_edit.as_ref().filter(|s| s.page == page)
                && (s.paths.iter().any(|p| path_bbox(p).is_some_and(|b| overlaps(b, region)))
                    || active_bbox(s).is_some_and(|(_, b)| overlaps(b, region)))
            {
                return;
            }
            (region, doc.vector_paths_in_region(page, region), doc.edit_generation())
        };
        match read {
            Ok(paths) if paths.is_empty() => {
                if let Some(view) = self.views.get_mut(index) {
                    view.vector_edit = None;
                }
            }
            Ok(paths) => {
                let mut state = VectorEditState::new(page, region, paths, generation);
                if click {
                    state.from_click = true;
                    state.selected = Some(0);
                }
                if let Some(view) = self.views.get_mut(index) {
                    view.vector_edit = Some(state);
                }
            }
            Err(e) => match pdfcraft_engine::vector_json::too_many(&e) {
                Some(n) => {
                    if let Some(view) = self.views.get_mut(index) {
                        view.vector_edit = None;
                    }
                    self.notify(format!(
                        "That area holds more than {MAX_OBJECTS} lines ({n} found). Drag a smaller rectangle, or click a single line to pick it up on its own."
                    ));
                }
                None => self.notify_error(e),
            },
        }
    }

    /// Read the picked-up paths again after the document changed under them.
    pub(crate) fn refresh_vectors(&mut self, index: usize) {
        let Some(id) = self.views.get(index).map(|v| v.id) else { return };
        let Some(doc) = self.session.get(id) else { return };
        let generation = doc.edit_generation();
        if let Some(view) = self.views.get_mut(index) {
            refresh(view, generation, |page, region| doc.vector_paths_in_region(page, region).ok());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_list_every_draggable_point_once() {
        let path = VectorPath {
            id: 0,
            span: [0, 1],
            ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            paint_op: "S".into(),
            segments: vec![
                PathSeg::MoveTo([0.0, 0.0]),
                PathSeg::CurveTo([1.0, 1.0], [2.0, 1.0], [3.0, 0.0]),
                PathSeg::LineTo([4.0, 0.0]),
                PathSeg::Close,
            ],
            bbox: [0.0; 4],
            stroke_width: 1.0,
            color: [0.0; 3],
            closed: true,
        };
        let h = handles(&path);
        assert_eq!(h.len(), 5, "move, two control points and the end of the curve, line end");
        let mut moved = path.clone();
        set_point(&mut moved.segments[1], VectorHandle::Ctrl2, [9.0, 9.0]);
        assert_eq!(point_of(&moved.segments[1], VectorHandle::Ctrl2), Some([9.0, 9.0]));
        assert_eq!(point_of(&moved.segments[0], VectorHandle::Ctrl1), None, "a move has no control point");
    }

    #[test]
    fn shift_snaps_to_multiples_of_45_degrees() {
        let p = snap_angle([0.0, 0.0], [10.0, 1.0]);
        assert!((p[0] - 10.0_f64.hypot(1.0)).abs() < 1e-9 && p[1].abs() < 1e-9, "{p:?}");
        let q = snap_angle([0.0, 0.0], [5.0, 6.0]);
        assert!((q[0] - q[1]).abs() < 1e-9, "{q:?}");
        assert_eq!(snap_angle([1.0, 1.0], [1.0, 1.0]), [1.0, 1.0]);
    }

    #[test]
    fn distance_to_a_segment_clamps_to_its_ends() {
        let (a, b) = (Pos2::new(0.0, 0.0), Pos2::new(10.0, 0.0));
        assert!((distance_to_segment(Pos2::new(5.0, 3.0), a, b) - 3.0).abs() < 1e-6);
        assert!((distance_to_segment(Pos2::new(-4.0, 3.0), a, b) - 5.0).abs() < 1e-6);
        assert!((distance_to_segment(Pos2::new(1.0, 1.0), a, a) - 2.0_f32.sqrt()).abs() < 1e-6);
    }

    fn line_path(id: usize, a: [f64; 2], b: [f64; 2]) -> VectorPath {
        VectorPath {
            id,
            span: [0, 1],
            ctm: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            paint_op: "S".into(),
            segments: vec![PathSeg::MoveTo(a), PathSeg::LineTo(b)],
            bbox: [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])],
            stroke_width: 1.0,
            color: [0.0; 3],
            closed: false,
        }
    }

    #[test]
    fn group_bbox_and_resize_box_eligibility() {
        let p0 = line_path(0, [10.0, 20.0], [30.0, 40.0]);
        let p1 = line_path(1, [50.0, 10.0], [80.0, 60.0]);
        assert_eq!(group_bbox(&[p0.clone(), p1.clone()]), Some([10.0, 10.0, 80.0, 60.0]));

        let mut single = VectorEditState::new(0, [0.0; 4], vec![p0.clone()], 1);
        assert!(!has_resize_box(&single), "single unselected path has no resize box");
        single.selected = Some(0);
        assert!(has_resize_box(&single), "single selected path has resize box");

        let mut multi = VectorEditState::new(0, [0.0; 4], vec![p0, p1], 1);
        assert!(has_resize_box(&multi), "unselected multi-path group has resize box");
        multi.selected = Some(1);
        assert!(has_resize_box(&multi));
    }

    #[test]
    fn resize_factors_8_handles_corners_and_midpoints() {
        let bbox = [10.0, 20.0, 30.0, 40.0];
        let (anchor, sx, sy) = resize_factors_8(bbox, 1, 1, [50.0, 50.0], false);
        assert_eq!(anchor, [10.0, 20.0]);
        assert!((sx - 2.0).abs() < 1e-9 && (sy - 2.0).abs() < 1e-9, "proportional corner");

        let (_, sx, sy) = resize_factors_8(bbox, 1, 1, [50.0, 50.0], true);
        assert!((sx - 2.0).abs() < 1e-9 && (sy - 1.5).abs() < 1e-9, "shift unlocks corner");

        let (anchor_top, sx, sy) = resize_factors_8(bbox, 0, 1, [25.0, 60.0], false);
        assert_eq!(anchor_top, [20.0, 20.0]);
        assert!((sx - 1.0).abs() < 1e-9 && (sy - 2.0).abs() < 1e-9, "vertical midpoint");

        let (anchor_left, sx, sy) = resize_factors_8(bbox, -1, 0, [0.0, 30.0], false);
        assert_eq!(anchor_left, [30.0, 30.0]);
        assert!((sx - 1.5).abs() < 1e-9 && (sy - 1.0).abs() < 1e-9, "horizontal midpoint");
    }
}
