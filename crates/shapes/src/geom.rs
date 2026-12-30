//! Rectangles in logical pixels, measured from the top-left of the island.

/// An axis-aligned rectangle. `x` and `y` are the top-left corner, `w` and `h` the size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Shorthand for [`Rect`].
pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }

    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }

    /// Whether the point lies inside: left and top edges belong to the rectangle, right and
    /// bottom edges do not.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Shrink by `dx` on both sides and `dy` at the top and bottom.
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        rect(
            self.x + dx,
            self.y + dy,
            (self.w - 2.0 * dx).max(0.0),
            (self.h - 2.0 * dy).max(0.0),
        )
    }

    /// Grow by `dx` on both sides and `dy` at the top and bottom; useful for hit areas.
    pub fn inflate(&self, dx: f32, dy: f32) -> Rect {
        self.inset(-dx, -dy)
    }

    /// Move by `(dx, dy)` without changing the size.
    pub fn offset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, self.w, self.h)
    }

    /// A rectangle of size `w × h` centred on this one.
    pub fn centered(&self, w: f32, h: f32) -> Rect {
        rect(self.cx() - w / 2.0, self.cy() - h / 2.0, w, h)
    }

    /// Where this rectangle lands when a width of `width` is laid out from right to left.
    pub fn mirror(&self, width: f32) -> Rect {
        rect(width - self.right(), self.y, self.w, self.h)
    }

    /// Two rectangles share at least a point of positive area.
    pub fn overlaps(&self, other: &Rect) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_and_centre() {
        let r = rect(10.0, 20.0, 30.0, 40.0);
        assert_eq!(
            (r.right(), r.bottom(), r.cx(), r.cy()),
            (40.0, 60.0, 25.0, 40.0)
        );
        assert_eq!(r.centered(10.0, 10.0), rect(20.0, 35.0, 10.0, 10.0));
    }

    #[test]
    fn contains_uses_half_open_edges() {
        let r = rect(0.0, 0.0, 10.0, 10.0);
        assert!(r.contains(0.0, 0.0));
        assert!(r.contains(9.99, 9.99));
        assert!(!r.contains(10.0, 5.0));
        assert!(!r.contains(5.0, 10.0));
        assert!(!r.contains(-0.01, 5.0));
    }

    #[test]
    fn inset_and_inflate_clamp_to_empty() {
        let r = rect(10.0, 10.0, 20.0, 10.0);
        assert_eq!(r.inset(2.0, 1.0), rect(12.0, 11.0, 16.0, 8.0));
        assert_eq!(r.inset(50.0, 50.0), rect(60.0, 60.0, 0.0, 0.0));
        assert_eq!(r.inflate(2.0, 1.0), rect(8.0, 9.0, 24.0, 12.0));
        assert_eq!(r.inset(2.0, 1.0).inflate(2.0, 1.0), r);
    }

    #[test]
    fn mirroring_twice_restores_the_rectangle() {
        let r = rect(10.0, 5.0, 30.0, 20.0);
        assert_eq!(r.mirror(100.0), rect(60.0, 5.0, 30.0, 20.0));
        assert_eq!(r.mirror(100.0).mirror(100.0), r);
    }

    #[test]
    fn overlap_needs_positive_area() {
        let a = rect(0.0, 0.0, 10.0, 10.0);
        assert!(a.overlaps(&rect(5.0, 5.0, 10.0, 10.0)));
        assert!(!a.overlaps(&rect(10.0, 0.0, 10.0, 10.0)));
        assert!(!a.overlaps(&rect(-10.0, 0.0, 10.0, 10.0)));
    }
}
