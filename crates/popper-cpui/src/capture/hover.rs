use popper_core::capture::{
    CaptureCandidate, CapturePoint, CaptureRect, CaptureTarget, hit_test::candidate_chain,
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const DEBOUNCE: Duration = Duration::from_millis(16);
pub struct HoverQuery {
    pub point: CapturePoint,
    pub revision: u64,
    pub generation: u64,
}
struct ManualChoice {
    candidate: Option<CaptureCandidate>,
    point: CapturePoint,
    target: Option<usize>,
    pending: i32,
}
pub struct CaptureHover {
    point: Option<CapturePoint>,
    revision: u64,
    generation: u64,
    in_flight: bool,
    scheduled_at: Option<Instant>,
    retries: u8,
    recognizing: bool,
    cache: VecDeque<(Option<usize>, Vec<CaptureCandidate>)>,
    items: Vec<CaptureCandidate>,
    index: usize,
    nav_point: CapturePoint,
    nav_target: Option<usize>,
    manual: Option<ManualChoice>,
}
impl Default for CaptureHover {
    fn default() -> Self {
        Self {
            point: None,
            revision: 0,
            generation: 0,
            in_flight: false,
            scheduled_at: None,
            retries: 0,
            recognizing: false,
            cache: VecDeque::new(),
            items: vec![],
            index: 0,
            nav_point: CapturePoint { x: 0, y: 0 },
            nav_target: None,
            manual: None,
        }
    }
}
impl CaptureHover {
    pub fn current(&self) -> Option<&CaptureCandidate> {
        self.items.get(self.index)
    }
    pub fn candidates(&self) -> &[CaptureCandidate] {
        &self.items
    }
    pub fn reset(&mut self) {
        // A reply from before reset must never finish a later request.
        *self = Self {
            generation: self.generation,
            ..Self::default()
        };
    }
    pub fn update_pointer(
        &mut self,
        at: CapturePoint,
        targets: &[CaptureTarget],
        screen: CaptureRect,
        scale: (f32, f32),
    ) {
        if self
            .point
            .as_ref()
            .is_some_and(|p| p.x == at.x && p.y == at.y)
        {
            return;
        }
        self.point = Some(at);
        self.revision += 1;
        self.retries = 0;
        self.recognizing = true;
        self.refresh(targets, screen, scale);
        if !self.in_flight && self.scheduled_at.is_none() {
            self.scheduled_at = Some(Instant::now() + DEBOUNCE);
        }
    }
    pub fn take_due_query(&mut self, now: Instant) -> Option<HoverQuery> {
        if self.in_flight || now < self.scheduled_at? {
            return None;
        }
        let point = self.point.clone()?;
        self.scheduled_at = None;
        self.in_flight = true;
        self.generation += 1;
        Some(HoverQuery {
            point,
            revision: self.revision,
            generation: self.generation,
        })
    }
    pub fn next_wake_delay(&self, now: Instant) -> Option<Duration> {
        if self.in_flight {
            return None;
        }
        Some(self.scheduled_at?.saturating_duration_since(now))
    }
    pub fn on_result(
        &mut self,
        query: HoverQuery,
        target_index: Option<usize>,
        candidates: Vec<CaptureCandidate>,
        pending: bool,
        targets: &[CaptureTarget],
        screen: CaptureRect,
        scale: (f32, f32),
    ) {
        if !self.in_flight || query.generation != self.generation {
            return;
        }
        self.in_flight = false;
        self.cache.push_back((target_index, candidates));
        if self.cache.len() > 32 {
            self.cache.pop_front();
        }
        let moved = query.revision != self.revision;
        self.recognizing = moved || (pending && self.retries < 2);
        self.refresh(targets, screen, scale);
        if moved {
            self.scheduled_at = Some(Instant::now() + DEBOUNCE);
        } else if self.recognizing {
            self.retries += 1;
            self.scheduled_at = Some(Instant::now() + Duration::from_millis(32));
        }
    }
    fn refresh(&mut self, targets: &[CaptureTarget], screen: CaptureRect, scale: (f32, f32)) {
        let Some(at) = self.point.clone() else { return };
        let target = targets.iter().position(|t| t.rect.contains(at.x, at.y));
        let mut items: Vec<_> = self
            .cache
            .iter()
            .filter(|(key, _)| *key == target)
            .flat_map(|(_, list)| list)
            .filter(|c| c.rect.contains(at.x, at.y))
            .cloned()
            .collect();
        if let Some(i) = target {
            let t = &targets[i];
            items.extend(
                t.controls
                    .iter()
                    .filter(|c| c.rect.contains(at.x, at.y))
                    .cloned(),
            );
            items.push(CaptureCandidate {
                rect: t.rect,
                label: t.label.clone(),
            });
        } else {
            items.push(CaptureCandidate {
                rect: CaptureRect {
                    x: 0,
                    y: 0,
                    ..screen
                },
                label: "全屏".into(),
            });
        }
        self.items = candidate_chain(items, at.x, at.y);
        self.index = 0;
        if self.manual.as_ref().is_some_and(|m| {
            m.target != target
                || m.candidate
                    .as_ref()
                    .is_some_and(|c| !c.rect.contains(at.x, at.y))
                || ((at.x - m.point.x) as f32 * scale.0).hypot((at.y - m.point.y) as f32 * scale.1)
                    > 4.
        }) {
            self.manual = None;
        }
        if let Some(m) = &mut self.manual {
            // Keep the chosen branch even if a late provider reports a sibling.
            if let Some(chosen) = &m.candidate {
                self.items.retain(|c| {
                    let overlap = c.rect.intersect(chosen.rect);
                    overlap == Some(c.rect) || overlap == Some(chosen.rect)
                });
                self.items.push(chosen.clone());
                self.items = candidate_chain(std::mem::take(&mut self.items), at.x, at.y);
                self.index = self
                    .items
                    .iter()
                    .position(|c| c.rect == chosen.rect)
                    .unwrap_or(0);
            }
            let requested = self.index as i32 + m.pending;
            self.index = (requested.max(0) as usize).min(self.items.len().saturating_sub(1));
            m.pending = if self.recognizing {
                requested - self.index as i32
            } else {
                0
            };
            m.candidate = self.items.get(self.index).cloned();
        }
        self.nav_point = at;
        self.nav_target = target;
    }
    pub fn cycle(&mut self, direction: i32) {
        let requested = (self.index as i32 + self.manual.as_ref().map_or(0, |m| m.pending))
            .saturating_add(direction);
        self.index = (requested.max(0) as usize).min(self.items.len().saturating_sub(1));
        self.manual = Some(ManualChoice {
            candidate: self.current().cloned(),
            point: self.nav_point.clone(),
            target: self.nav_target,
            pending: if self.recognizing {
                (requested - self.index as i32).clamp(-64, 64)
            } else {
                0
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn async_hover_result_preserves_manual_wheel_selection() {
        let square = |size| CaptureRect {
            x: 0,
            y: 0,
            width: size,
            height: size,
        };
        let control = |size| CaptureCandidate {
            rect: square(size),
            label: "control".into(),
        };
        let targets = [CaptureTarget {
            rect: square(200),
            label: "window".into(),
            controls: vec![control(80)],
        }];
        let screen = square(400);
        let scale = (1., 1.);
        let mut hover = CaptureHover::default();
        hover.update_pointer(CapturePoint { x: 10, y: 10 }, &targets, screen, scale);
        let query = hover.take_due_query(Instant::now() + DEBOUNCE).unwrap();
        assert_eq!(hover.current().unwrap().rect, square(80));
        hover.cycle(1);
        assert_eq!(hover.current().unwrap().rect, targets[0].rect);
        hover.on_result(
            query,
            Some(0),
            vec![control(40)],
            false,
            &targets,
            screen,
            scale,
        );
        assert_eq!(hover.candidates()[0].rect, square(40));
        assert_eq!(hover.current().unwrap().rect, targets[0].rect);
    }
}
