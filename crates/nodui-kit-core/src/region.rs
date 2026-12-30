//! The part of the window that has to be drawn again.

use crate::geometry::Rect;

/// A set of rectangles that covers everything that changed, and as little else as it can.
///
/// It holds at most [`Region::MAX`] rectangles, so that a change on many places costs a renderer a few
/// larger rectangles rather than hundreds of small ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    rects: Vec<Rect>,
}

impl Region {
    /// The most rectangles a region holds.
    pub const MAX: usize = 8;

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    pub fn clear(&mut self) {
        self.rects.clear();
    }

    pub fn intersects(&self, rect: &Rect) -> bool {
        self.rects.iter().any(|r| r.intersects(rect))
    }

    /// The pixels in the region; where two rectangles overlap, they count twice.
    pub fn area(&self) -> f32 {
        self.rects.iter().map(Rect::area).sum()
    }

    /// Add `rect`. Two rectangles become one when that adds no area, and the pair that adds the least
    /// does when there is no room for another.
    pub fn add(&mut self, rect: Rect) {
        if rect.is_empty() {
            return;
        }
        let mut rect = rect;
        loop {
            if self.rects.iter().any(|r| r.contains_rect(&rect)) {
                return;
            }
            self.rects.retain(|r| !rect.contains_rect(r));
            let full = self.rects.len() >= Self::MAX;
            let best = self
                .rects
                .iter()
                .enumerate()
                .map(|(i, r)| (i, r.union(&rect).area() - r.area() - rect.area()))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            match best {
                // The union may now touch or hold others: go round again with it.
                Some((i, waste)) if full || waste <= 0.0 => {
                    rect = self.rects.swap_remove(i).union(&rect);
                }
                _ => {
                    self.rects.push(rect);
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covered(region: &Region, r: &Rect) -> bool {
        region.rects().iter().any(|x| x.contains_rect(r))
    }

    #[test]
    fn neighbours_join_and_distant_changes_stay_apart() {
        let mut region = Region::default();
        region.add(Rect::new(0.0, 0.0, 10.0, 10.0));
        region.add(Rect::new(10.0, 0.0, 20.0, 10.0));
        assert_eq!(region.rects(), [Rect::new(0.0, 0.0, 20.0, 10.0)]);
        region.add(Rect::new(500.0, 500.0, 510.0, 510.0));
        assert_eq!(region.rects().len(), 2);
        assert_eq!(region.area(), 300.0);
    }

    #[test]
    fn a_region_never_holds_more_than_its_limit_and_loses_nothing() {
        let mut region = Region::default();
        let all: Vec<Rect> = (0..100)
            .map(|i| {
                let (x, y) = ((i * 37 % 100) as f32 * 10.0, (i * 61 % 100) as f32 * 10.0);
                Rect::new(x, y, x + 4.0, y + 4.0)
            })
            .collect();
        for r in &all {
            region.add(*r);
            assert!(region.rects().len() <= Region::MAX);
        }
        for r in &all {
            assert!(covered(&region, r), "{r:?}");
        }
    }

    #[test]
    fn empty_and_not_a_number_rectangles_add_nothing() {
        let mut region = Region::default();
        region.add(Rect::EMPTY);
        region.add(Rect::new(5.0, 5.0, 1.0, 1.0));
        region.add(Rect::new(f32::NAN, 0.0, 1.0, 1.0));
        assert!(region.is_empty());
    }
}
