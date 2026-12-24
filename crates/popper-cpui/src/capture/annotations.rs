use cpui::{Key, Painter, Rect};
use popper_core::capture::{AnnotationPoint, AnnotationTool, CaptureAnnotation, CaptureRect};
use std::sync::Arc;

pub struct TextDraft {
    pub id: String,
    pub point: AnnotationPoint,
    pub text: String,
    pub color: String,
    pub width: u8,
}

impl TextDraft {
    pub fn edit(item: &CaptureAnnotation) -> Self {
        Self {
            id: item.id.clone(),
            point: item.points[0].clone(),
            text: item.text.clone().unwrap_or_default(),
            color: item.color.clone(),
            width: item.width.round().clamp(1., 32.) as u8,
        }
    }
}

#[derive(Default)]
pub struct AnnotationHistory {
    pub items: Vec<Arc<CaptureAnnotation>>,
    past: Vec<Vec<Arc<CaptureAnnotation>>>,
    future: Vec<Vec<Arc<CaptureAnnotation>>>,
}
impl AnnotationHistory {
    pub fn new(items: Vec<CaptureAnnotation>) -> Self {
        Self {
            items: items.into_iter().map(Arc::new).collect(),
            ..Self::default()
        }
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
    pub fn paint_editor(
        &self,
        p: &mut Painter,
        base: &image::RgbaImage,
        scale: f32,
        draft: Option<&CaptureAnnotation>,
        text: Option<&TextDraft>,
    ) {
        // Moving an existing annotation must keep it below any later mosaics.
        let new_draft = draft.filter(|d| !self.items.iter().any(|item| item.id == d.id));
        let visible = self
            .items
            .iter()
            .filter(|item| !text.is_some_and(|t| t.id == item.id))
            .map(|item| draft.filter(|d| d.id == item.id).unwrap_or(item))
            .chain(new_draft);
        super::scene::paint_annotations(p, base, visible, scale, (0., 0.));
    }
    pub fn selected_bounds(
        &self,
        id: &str,
        draft: Option<&CaptureAnnotation>,
        scale: f32,
    ) -> Option<Rect> {
        draft
            .into_iter()
            .chain(self.items.iter().map(AsRef::as_ref))
            .find(|i| i.id == id)
            .map(|i| annotation_bounds(i, scale))
    }
    pub fn snapshot(&mut self) {
        self.past.push(self.items.clone());
        if self.past.len() > 100 {
            self.past.remove(0);
        }
        self.future.clear();
    }
    pub fn push(&mut self, item: CaptureAnnotation) {
        self.snapshot();
        self.items.push(Arc::new(item));
    }
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.past.pop() else {
            return false;
        };
        self.future
            .push(std::mem::replace(&mut self.items, previous));
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.future.pop() else {
            return false;
        };
        self.past.push(std::mem::replace(&mut self.items, next));
        true
    }
    pub fn delete_by_id(&mut self, id: &str) -> bool {
        let Some(index) = self.items.iter().position(|i| i.id == id) else {
            return false;
        };
        self.snapshot();
        self.items.remove(index);
        true
    }
    pub fn replace_by_id(&mut self, item: CaptureAnnotation) {
        if let Some(slot) = self.items.iter_mut().find(|i| i.id == item.id) {
            *slot = Arc::new(item)
        } else {
            self.items.push(Arc::new(item))
        }
    }
    pub fn finish_text(&mut self, draft: TextDraft) -> Option<String> {
        let existing = self.items.iter().find(|i| i.id == draft.id);
        let empty = draft.text.trim().is_empty();
        if empty && existing.is_none() {
            return None;
        }
        if existing.is_some_and(|old| {
            old.text.as_ref() == Some(&draft.text)
                && old.color == draft.color
                && old.width == f64::from(draft.width)
                && old
                    .points
                    .first()
                    .is_some_and(|p| p.x == draft.point.x && p.y == draft.point.y)
        }) {
            return Some(draft.id);
        }
        self.snapshot();
        self.items.retain(|i| i.id != draft.id);
        if empty {
            return None;
        }
        self.items.push(Arc::new(CaptureAnnotation {
            id: draft.id.clone(),
            tool: AnnotationTool::Text,
            points: vec![draft.point],
            text: Some(draft.text),
            color: draft.color,
            width: draft.width.into(),
        }));
        Some(draft.id)
    }
}

pub fn annotation_bounds(item: &CaptureAnnotation, s: f32) -> Rect {
    let w = item.width as f32 * s;
    let first = &item.points[0];
    let (mut x, mut y) = (first.x as f32 * s, first.y as f32 * s);
    let (mut right, mut bottom) = (x, y);
    for p in &item.points {
        let (px, py) = (p.x as f32 * s, p.y as f32 * s);
        x = x.min(px);
        y = y.min(py);
        right = right.max(px);
        bottom = bottom.max(py);
    }
    if matches!(item.tool, AnnotationTool::Text) {
        let text = item.text.as_deref().unwrap_or_default();
        let size = (14. * s).max(w * 6.);
        let lines = text.split('\n');
        return Rect::new(
            x,
            y,
            lines
                .clone()
                .map(|l| l.chars().count())
                .max()
                .unwrap_or(1)
                .max(1) as f32
                * size,
            lines.count() as f32 * size * 1.3,
        );
    }
    Rect::new(x - w, y - w, right - x + 2. * w, bottom - y + 2. * w)
}

pub fn hit_annotation(
    items: &[Arc<CaptureAnnotation>],
    scale: f32,
    x: f32,
    y: f32,
) -> Option<&Arc<CaptureAnnotation>> {
    items.iter().rev().find(|item| {
        let r = annotation_bounds(item, scale);
        x >= r.x - 4. && x <= r.x + r.w + 4. && y >= r.y - 4. && y <= r.y + r.h + 4.
    })
}
pub fn translate_annotation(item: &CaptureAnnotation, dx: f64, dy: f64) -> CaptureAnnotation {
    let mut moved = item.clone();
    for p in &mut moved.points {
        p.x += dx;
        p.y += dy;
    }
    moved
}
pub fn translate_to_selection(
    items: &[Arc<CaptureAnnotation>],
    selection: CaptureRect,
) -> Vec<CaptureAnnotation> {
    items
        .iter()
        .map(|i| translate_annotation(i, -f64::from(selection.x), -f64::from(selection.y)))
        .collect()
}

pub fn constrained_end(
    tool: AnnotationTool,
    start: (f64, f64),
    end: (f64, f64),
    shift: bool,
    bounds: (f64, f64),
) -> AnnotationPoint {
    let (x, y) = if shift {
        let (dx, dy) = (end.0 - start.0, end.1 - start.1);
        let (u, v) = if matches!(tool, AnnotationTool::Arrow) {
            let step = std::f64::consts::FRAC_PI_4;
            let angle = (dy.atan2(dx) / step).round() * step;
            let len = dx.hypot(dy);
            (len * angle.cos(), len * angle.sin())
        } else {
            let side = dx.abs().max(dy.abs());
            (side.copysign(dx), side.copysign(dy))
        };
        (start.0 + u, start.1 + v)
    } else {
        end
    };
    AnnotationPoint {
        x: x.clamp(0., bounds.0),
        y: y.clamp(0., bounds.1),
    }
}

pub fn is_text_submit_shortcut(i: &cpui::Input) -> bool {
    i.preedit.is_empty()
        && if i.shortcuts.is_empty() {
            i.command && !i.shift && i.keys.contains(&Key::Enter)
        } else {
            i.shortcuts.iter().any(|k| {
                let cmd = if cfg!(target_os = "macos") {
                    k.mods.cmd && !k.mods.ctrl
                } else {
                    k.mods.ctrl && !k.mods.cmd
                };
                k.key == cpui::KeyCode::Named(Key::Enter) && cmd && !k.mods.alt && !k.mods.shift
            })
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle() -> CaptureAnnotation {
        CaptureAnnotation {
            id: "rect".into(),
            tool: AnnotationTool::Rectangle,
            points: vec![
                AnnotationPoint { x: 120., y: 70. },
                AnnotationPoint { x: 140., y: 90. },
            ],
            text: None,
            color: "#ff0000".into(),
            width: 2.,
        }
    }

    #[test]
    fn empty_and_unchanged_text_edits_preserve_redo_history() {
        let mut history = AnnotationHistory::default();
        history.push(rectangle());
        assert!(history.undo());
        assert!(history.can_redo());
        let draft = TextDraft {
            id: "text".into(),
            point: AnnotationPoint { x: 1., y: 2. },
            text: "  ".into(),
            color: "#ff0000".into(),
            width: 2,
        };
        assert_eq!(history.finish_text(draft), None);
        assert!(history.can_redo());
        assert!(history.redo());

        history.push(CaptureAnnotation {
            id: "text".into(),
            tool: AnnotationTool::Text,
            points: vec![AnnotationPoint { x: 1., y: 2. }],
            text: Some("hello".into()),
            ..rectangle()
        });
        assert!(history.undo());
        assert!(history.redo());
        assert!(history.delete_by_id("rect"));
        assert!(history.undo());
        let draft = TextDraft::edit(&history.items[1]);
        let snapshots = history.past.len();
        assert_eq!(history.finish_text(draft).as_deref(), Some("text"));
        assert_eq!(history.past.len(), snapshots);
        assert!(history.redo());
        assert_eq!(history.items.len(), 1);
        assert_eq!(history.items[0].id, "text");
    }

    #[test]
    fn translate_to_selection_converts_annotations_to_local_coords() {
        let items = [Arc::new(rectangle())];
        let selection = CaptureRect {
            x: 100,
            y: 50,
            width: 200,
            height: 120,
        };
        let local = translate_to_selection(&items, selection);
        let point = &local[0].points[0];
        assert_eq!((point.x, point.y), (20., 20.));
        let original = &items[0].points[0];
        assert_eq!((original.x, original.y), (120., 70.));
    }

    #[test]
    fn constrained_end_snaps_arrow_and_square_with_shift() {
        let start = (10., 10.);
        let bounds = (100., 100.);
        let square = constrained_end(AnnotationTool::Rectangle, start, (50., 25.), true, bounds);
        assert_eq!((square.x, square.y), (50., 50.));

        let arrow = constrained_end(AnnotationTool::Arrow, start, (30., 12.), true, bounds);
        assert!((arrow.y - 10.).abs() < 1e-9);

        let diagonal = constrained_end(AnnotationTool::Arrow, start, (30., 28.), true, bounds);
        assert!((diagonal.x - diagonal.y).abs() < 1e-9);

        let clipped = constrained_end(AnnotationTool::Rectangle, start, (50., 5.), true, bounds);
        assert_eq!((clipped.x, clipped.y), (50., 0.));
    }
}
