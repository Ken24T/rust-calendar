//! Decide how much space a window needs independently of the active desktop.
//! The stored rectangle always describes the expanded window.
use super::{ResolvedOrientation, CARD_PADDING, CONTAINER_MIN_HEIGHT, CONTAINER_MIN_WIDTH};
use crate::services::countdown::{CountdownCardGeometry as Geometry, LayoutOrientation};
use egui::{vec2, Vec2};

#[derive(Clone, Copy)]
pub struct WindowLayout {
    pub count: usize,
    pub collapsed: bool,
    pub orientation: LayoutOrientation,
    pub card_size: Vec2,
}

pub struct Placement {
    /// Logical rectangle on the user's preferred display, before any recovery.
    pub expanded: Geometry,
    pub first: bool,
    pub resize: bool,
    pub save: Option<Geometry>,
    collapsed: bool,
}

impl WindowLayout {
    fn default_geometry(self) -> Geometry {
        let count = self.count.max(1) as f32;
        let extent = |size: f32, n: f32| (size + CARD_PADDING) * n + CARD_PADDING;
        let horizontal = self.orientation == LayoutOrientation::Landscape;
        let columns = if horizontal { count } else { 1.0 };
        let rows = if horizontal { 1.0 } else { count };
        Geometry {
            x: 100.0,
            y: 100.0,
            width: extent(self.card_size.x, columns).max(CONTAINER_MIN_WIDTH),
            height: extent(self.card_size.y, rows).clamp(CONTAINER_MIN_HEIGHT, 600.0),
        }
    }

    pub fn plan(self, previous: Option<Self>, saved: Option<Geometry>) -> Placement {
        let before = previous.unwrap_or(self);
        let stored = saved.filter(Geometry::is_plausible);
        let mut expanded = stored.unwrap_or_else(|| self.default_geometry());
        // Older versions could persist a 48-point header as the whole
        // window. Preserve its origin and width when expanding it.
        if expanded.height < CONTAINER_MIN_HEIGHT {
            expanded.height = before.default_geometry().height;
        }
        let count_changed = self.count != before.count;
        if count_changed && stored.is_some() {
            let delta = self.count.max(1) as f32 - before.count.max(1) as f32;
            let size = vec2(expanded.width, expanded.height);
            match ResolvedOrientation::resolve(self.orientation, size) {
                ResolvedOrientation::Horizontal => {
                    expanded.width = (expanded.width + (self.card_size.x + CARD_PADDING) * delta)
                        .max(CONTAINER_MIN_WIDTH);
                }
                ResolvedOrientation::Vertical => {
                    expanded.height = (expanded.height + (self.card_size.y + CARD_PADDING) * delta)
                        .max(CONTAINER_MIN_HEIGHT);
                }
            }
        }
        // A card added while collapsed affects the next expansion, never the header height.
        let save = (count_changed && saved != Some(expanded)).then_some(expanded);
        Placement {
            expanded,
            first: previous.is_none(),
            resize: previous.is_none() || count_changed || self.collapsed != before.collapsed,
            save,
            collapsed: self.collapsed,
        }
    }
}

impl Placement {
    pub fn visible_size(&self, placed: Geometry) -> Vec2 {
        let height = if self.collapsed {
            CONTAINER_MIN_HEIGHT
        } else {
            placed.height
        };
        vec2(placed.width, height)
    }

    /// A compositor can report the old size while handling a resize. In
    /// particular the collapsed height must never replace the expanded size.
    pub fn geometry_change(
        &self,
        saved: Option<Geometry>,
        placed: Geometry,
        measured: Option<Geometry>,
    ) -> Option<Geometry> {
        if self.resize || self.collapsed || (saved.is_some() && placed != self.expanded) {
            return self.save;
        }
        let current = measured.filter(Geometry::is_plausible)?;
        let changed = saved.is_none_or(|old| {
            (old.x - current.x).abs() > 1.0
                || (old.y - current.y).abs() > 1.0
                || (old.width - current.width).abs() > 1.0
                || (old.height - current.height).abs() > 1.0
        });
        changed.then_some(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAVED: Geometry = Geometry {
        x: -550.0,
        y: 40.0,
        width: 280.0,
        height: 400.0,
    };

    fn window(count: usize, orientation: LayoutOrientation) -> WindowLayout {
        WindowLayout {
            count,
            orientation,
            collapsed: false,
            card_size: vec2(120.0, 110.0),
        }
    }

    #[test]
    fn startup_uses_saved_size_or_fits_initial_orientation() {
        let vertical = window(3, LayoutOrientation::Auto);
        let horizontal = window(3, LayoutOrientation::Landscape);
        let plan = vertical.plan(None, Some(SAVED));
        assert!(plan.first && plan.resize);
        assert_eq!(plan.expanded, SAVED);
        assert_eq!(
            plan.geometry_change(
                Some(SAVED),
                SAVED,
                Some(Geometry {
                    width: 500.0,
                    ..SAVED
                })
            ),
            None
        );
        let initial = vertical.plan(None, None);
        assert_eq!(initial.visible_size(initial.expanded), vec2(136.0, 362.0));
        let initial = horizontal.plan(None, None);
        assert_eq!(initial.visible_size(initial.expanded), vec2(392.0, 126.0));
    }

    #[test]
    fn growth_respects_an_orientation_override_and_saves_once() {
        let previous = window(2, LayoutOrientation::Portrait);
        let current = window(3, LayoutOrientation::Landscape);
        let plan = current.plan(Some(previous), Some(SAVED));
        let grown = Geometry {
            width: 408.0,
            ..SAVED
        };
        assert_eq!(plan.expanded, grown);
        // A measurement from before the resize must not undo the new width.
        assert_eq!(
            plan.geometry_change(Some(SAVED), grown, Some(SAVED)),
            Some(grown)
        );
        let steady = current.plan(Some(current), Some(grown));
        assert!(!steady.resize);
        assert_eq!(
            steady.geometry_change(Some(grown), grown, Some(grown)),
            None
        );
        let removed = window(2, LayoutOrientation::Landscape).plan(Some(current), Some(grown));
        assert_eq!(removed.save, Some(SAVED));
        let wide = Geometry {
            width: 800.0,
            ..SAVED
        };
        let portrait = window(4, LayoutOrientation::Portrait).plan(Some(current), Some(wide));
        assert_eq!(
            portrait.expanded,
            Geometry {
                height: 518.0,
                ..wide
            }
        );
    }

    #[test]
    fn legacy_header_keeps_the_saved_origin_and_recovers_the_card_area() {
        let closed = WindowLayout {
            collapsed: true,
            ..window(2, LayoutOrientation::Portrait)
        };
        let header = Geometry {
            height: 48.0,
            ..SAVED
        };
        let plan = window(3, LayoutOrientation::Portrait).plan(Some(closed), Some(header));
        assert_eq!(
            plan.expanded,
            Geometry {
                height: 362.0,
                ..SAVED
            }
        );
    }

    #[test]
    fn collapse_and_expand_never_save_the_header_height() {
        let open = window(2, LayoutOrientation::Auto);
        let folded = WindowLayout {
            collapsed: true,
            ..open
        };
        let header = Geometry {
            height: CONTAINER_MIN_HEIGHT,
            ..SAVED
        };
        let closed = folded.plan(Some(open), Some(SAVED));
        assert_eq!(closed.visible_size(SAVED), vec2(SAVED.width, header.height));
        assert_eq!(
            closed.geometry_change(Some(SAVED), SAVED, Some(header)),
            None
        );
        let still = folded.plan(Some(folded), Some(SAVED));
        assert!(!still.resize);
        assert_eq!(
            still.geometry_change(Some(SAVED), SAVED, Some(header)),
            None
        );
        let more = WindowLayout { count: 3, ..folded }.plan(Some(folded), Some(SAVED));
        assert_eq!(more.visible_size(more.expanded).y, header.height);
        assert_eq!(more.save.unwrap().height, 518.0);
        let expanded = open.plan(Some(folded), Some(SAVED));
        assert!(expanded.resize);
        assert_eq!(expanded.visible_size(SAVED).y, SAVED.height);
        assert_eq!(
            expanded.geometry_change(Some(SAVED), SAVED, Some(header)),
            None
        );
    }

    #[test]
    fn fallback_and_tiny_measurements_do_not_replace_saved_display() {
        let frame = window(3, LayoutOrientation::Auto);
        let plan = frame.plan(Some(frame), Some(SAVED));
        let temporary = Geometry {
            x: 80.0,
            y: 80.0,
            ..SAVED
        };
        let moved = Geometry {
            x: 150.0,
            ..temporary
        };
        assert_eq!(
            plan.geometry_change(Some(SAVED), temporary, Some(moved)),
            None
        );
        assert_eq!(frame.plan(None, Some(SAVED)).expanded, SAVED);
        assert_eq!(
            plan.geometry_change(Some(SAVED), SAVED, Some(Geometry::default())),
            None
        );
        assert_eq!(
            plan.geometry_change(
                Some(SAVED),
                SAVED,
                Some(Geometry {
                    x: SAVED.x + 1.0,
                    ..SAVED
                })
            ),
            None
        );
        assert_eq!(
            plan.geometry_change(Some(SAVED), SAVED, Some(moved)),
            Some(moved)
        );
        let add = window(4, LayoutOrientation::Auto).plan(Some(frame), Some(SAVED));
        assert_eq!(
            add.geometry_change(Some(SAVED), temporary, Some(moved)),
            Some(Geometry {
                height: 518.0,
                ..SAVED
            })
        );
    }
}
