//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape lives in a single compositor property set as five scalars (`x`, `y`, `w`, `h`, `r`).
//! Springs animate those numbers inside the compositor and every visual is an expression of them,
//! so the backdrop, tint, rim and shadow can never drift apart.

use crate::gfx::Gfx;
use crate::painter::Bitmap;
use buddy_motion::{Animated, Spring};
use buddy_shapes::{rect, Color, Palette, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

const NAMES: [&HSTRING; 5] = [h!("x"), h!("y"), h!("w"), h!("h"), h!("r")];

pub fn ui_color(color: Color) -> windows::UI::Color {
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color {
        A: channel(color.a),
        R: channel(color.r),
        G: channel(color.g),
        B: channel(color.b),
    }
}

fn single(value: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(value)?.cast()
}

fn time_span(duration: Duration) -> TimeSpan {
    TimeSpan {
        Duration: (duration.as_nanos() / 100) as i64,
    }
}

/// How the glass gets what is behind it; shared by every piece on one overlay.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred elsewhere once. It is drawn from the overlay's origin.
    Wallpaper(CompositionBrush),
    /// An opaque colour from the palette, for transparency effects being off.
    Solid,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    shadow: Option<CompositionNineGridBrush>,
    shadow_reach: f32,
}

impl GlassStyle {
    /// Builds the shadow texture and the brush that stretches it around a piece of glass.
    /// `strength` is 0 for no shadow at all; `scale` is the display scale.
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, strength: f32) -> Result<Self> {
        let reach = (34.0 * scale).round().max(1.0);
        let corner = (22.0 * scale).round().max(0.0);
        let shadow = if strength > 0.0 {
            let inset = reach + corner;
            let n = (inset * 2.0) as u32 + 2;
            let pixels = shadow_pixels(n, reach, corner, strength);
            let image = Bitmap::new(n, n, pixels);
            let layer = gfx.layer()?;
            layer.paint(n as f32, n as f32, 1.0, |p| {
                p.image(&image, rect(0.0, 0.0, n as f32, n as f32), 0.0, 1.0);
            })?;
            layer.stretch()?;
            let nine = gfx.compositor.CreateNineGridBrush()?;
            nine.SetInsets(inset)?;
            nine.SetSource(layer.brush())?;
            Some(nine)
        } else {
            None
        };
        Ok(Self {
            backdrop,
            shadow,
            shadow_reach: reach,
        })
    }
}

/// The soft shadow behind the glass: a wide fall-off and a tighter contact shadow.
fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32) -> Vec<u8> {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let px = (x as f32 + 0.5 - half).abs();
            let py = (y as f32 + 0.5 - half).abs();
            let qx = px - edge + corner;
            let qy = py - edge + corner;
            let outside = qx.max(0.0).hypot(qy.max(0.0));
            let inside = qx.max(qy).min(0.0);
            let distance = outside + inside - corner;
            let soft = (1.0 - (distance / reach + 0.12).clamp(0.0, 1.0)).powi(3) * 0.62;
            let tight = (1.0 - (distance / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * 0.30;
            let alpha = ((soft + tight) * strength).clamp(0.0, 1.0);
            // Premultiplied black.
            out.extend_from_slice(&[0, 0, 0, (alpha * 255.0).round() as u8]);
        }
    }
    out
}

/// Where a piece of glass is, in logical pixels of its overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

impl Shape {
    pub fn new(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Self {
        Self {
            rect: rect(x, y, w, h),
            radius,
        }
    }
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    shadow: SpriteVisual,
    rim: ShapeVisual,
    /// Clipped to the glass shape.
    pub content: ContainerVisual,
    /// Above the rim and not clipped.
    pub above: ContainerVisual,
    overlay: Cell<Vector2>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    wallpaper: Cell<bool>,
}

impl Glass {
    /// Creates glass covering an overlay of `overlay` logical pixels. It starts hidden at the
    /// origin; call [`Glass::style`], [`Glass::move_to`] and [`Glass::show`].
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Self> {
        let c = &gfx.compositor;
        let overlay_size = Vector2 {
            X: overlay.0,
            Y: overlay.1,
        };
        let props = c.CreatePropertySet()?;
        for name in NAMES {
            props.InsertScalar(name, 0.0)?;
        }

        let pos2 = expr(c, &props, "Vector2(g.x, g.y)")?;
        let pos3 = expr(c, &props, "Vector3(g.x, g.y, 0)")?;
        let size = expr(c, &props, "Vector2(g.w, g.h)")?;
        let radius = expr(
            c,
            &props,
            "Vector2(Min(g.r, Min(g.w, g.h) / 2), Min(g.r, Min(g.w, g.h) / 2))",
        )?;

        let geometry = c.CreateRoundedRectangleGeometry()?;
        geometry.StartAnimation(h!("Offset"), &pos2)?;
        geometry.StartAnimation(h!("Size"), &size)?;
        geometry.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(overlay_size)?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geometry)?)?;

        let backdrop = c.CreateSpriteVisual()?;
        let tint = c.CreateSpriteVisual()?;
        for visual in [&backdrop, &tint] {
            visual.StartAnimation(h!("Offset"), &pos3)?;
            visual.StartAnimation(h!("Size"), &size)?;
            body.Children()?.InsertAtTop(visual)?;
        }
        let content = c.CreateContainerVisual()?;
        // Content is laid out in capsule-relative coordinates and clipped by the body geometry.
        content.StartAnimation(h!("Offset"), &pos3)?;
        content.StartAnimation(h!("Size"), &size)?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;
        above.SetSize(overlay_size)?;

        let rim = c.CreateShapeVisual()?;
        rim.SetSize(overlay_size)?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.StartAnimation(
            h!("Offset"),
            &expr(c, &props, "Vector2(g.x + 0.5, g.y + 0.5)")?,
        )?;
        line.StartAnimation(
            h!("Size"),
            &expr(c, &props, "Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))")?,
        )?;
        line.StartAnimation(
            h!("CornerRadius"),
            &expr(
                c,
                &props,
                "Vector2(Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0), Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0))",
            )?,
        )?;
        let outline = c.CreateSpriteShapeWithGeometry(&line)?;
        outline.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&outline)?;

        let children = root.Children()?;
        children.InsertAtTop(&shadow)?;
        children.InsertAtTop(&body)?;
        children.InsertAtTop(&rim)?;
        children.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;

        Ok(Self {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            tint,
            shadow,
            rim,
            content,
            above,
            overlay: Cell::new(overlay_size),
            values: RefCell::new([
                Animated::new(0.0),
                Animated::new(0.0),
                Animated::new(0.0),
                Animated::new(0.0),
                Animated::new(0.0),
            ]),
            visible: Cell::new(false),
            wallpaper: Cell::new(false),
        })
    }

    fn expression(&self, text: &str) -> Result<ExpressionAnimation> {
        expr(&self.gfx.compositor, &self.props, text)
    }

    /// Applies colours and backdrop choice. Call again whenever the palette or display settings
    /// change.
    pub fn style(&self, style: &GlassStyle, palette: &Palette) -> Result<()> {
        let c = &self.gfx.compositor;

        match &style.backdrop {
            Backdrop::Live => {
                self.wallpaper.set(false);
                match c.CreateHostBackdropBrush() {
                    Ok(brush) => self.backdrop.SetBrush(&brush)?,
                    Err(_) => self
                        .backdrop
                        .SetBrush(&c.CreateColorBrushWithColor(ui_color(palette.solid))?)?,
                }
                self.backdrop
                    .StartAnimation(h!("Offset"), &self.expression("Vector3(g.x, g.y, 0)")?)?;
                self.backdrop
                    .StartAnimation(h!("Size"), &self.expression("Vector2(g.w, g.h)")?)?;
            }
            Backdrop::Wallpaper(brush) => {
                self.wallpaper.set(true);
                self.backdrop.SetBrush(brush)?;
                self.backdrop.StopAnimation(h!("Offset"))?;
                self.backdrop.StopAnimation(h!("Size"))?;
                self.backdrop.SetOffset(Vector3::default())?;
                self.backdrop.SetSize(self.overlay.get())?;
            }
            Backdrop::Solid => {
                self.wallpaper.set(false);
                self.backdrop
                    .SetBrush(&c.CreateColorBrushWithColor(ui_color(palette.solid))?)?;
                self.backdrop
                    .StartAnimation(h!("Offset"), &self.expression("Vector3(g.x, g.y, 0)")?)?;
                self.backdrop
                    .StartAnimation(h!("Size"), &self.expression("Vector2(g.w, g.h)")?)?;
            }
        }

        let tint = c.CreateLinearGradientBrush()?;
        tint.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        tint.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        tint.ColorStops()?
            .Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(palette.tint.0))?)?;
        tint.ColorStops()?
            .Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(palette.tint.1))?)?;
        self.tint.SetBrush(&tint)?;

        let rim = c.CreateLinearGradientBrush()?;
        rim.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        rim.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
        rim.ColorStops()?
            .Append(&c.CreateColorGradientStopWithOffsetAndColor(0.0, ui_color(palette.rim.0))?)?;
        rim.ColorStops()?
            .Append(&c.CreateColorGradientStopWithOffsetAndColor(1.0, ui_color(palette.rim.1))?)?;
        let outline: CompositionSpriteShape = self.rim.Shapes()?.GetAt(0)?.cast()?;
        outline.SetStrokeBrush(&rim)?;
        outline.SetStrokeThickness(1.0)?;

        match &style.shadow {
            Some(shadow) => {
                self.shadow.SetBrush(shadow)?;
                let reach = style.shadow_reach;
                self.shadow.StartAnimation(
                    h!("Offset"),
                    &self.expression(&format!("Vector3(g.x - {reach}, g.y - {reach}, 0)"))?,
                )?;
                self.shadow.StartAnimation(
                    h!("Size"),
                    &self.expression(&format!(
                        "Vector2(g.w + {}, g.h + {})",
                        reach * 2.0,
                        reach * 2.0
                    ))?,
                )?;
            }
            None => {
                self.shadow.SetBrush(None::<&CompositionBrush>)?;
            }
        }
        Ok(())
    }

    /// Updates the size of the overlay the expressions and clips live in.
    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let size = Vector2 { X: w, Y: h };
        self.overlay.set(size);
        self.rim.SetSize(size)?;
        if let Ok(parent) = self.content.Parent() {
            parent.cast::<Visual>()?.SetSize(size)?;
        }
        self.above.SetSize(size)?;
        if self.wallpaper.get() {
            self.backdrop.SetSize(size)?;
        }
        Ok(())
    }

    fn numbers(shape: Shape) -> [f32; 5] {
        [
            shape.rect.x,
            shape.rect.y,
            shape.rect.w,
            shape.rect.h,
            shape.radius,
        ]
    }

    /// Heads for `shape`, either on `spring` or immediately with `None`.
    pub fn move_to(&self, shape: Shape, spring: Option<Spring>) -> Result<()> {
        let now = Instant::now();
        let target = Self::numbers(shape);
        let mut values = self.values.borrow_mut();
        for (i, animated) in values.iter_mut().enumerate() {
            if animated.target() == target[i] && (spring.is_some() || animated.settled(now)) {
                continue;
            }
            drive(
                &self.gfx.compositor,
                &self.props,
                NAMES[i],
                animated,
                target[i],
                spring,
                now,
            )?;
        }
        Ok(())
    }

    /// Moves immediately; this is [`Glass::move_to`] without a spring.
    pub fn set_shape(&self, shape: Shape) -> Result<()> {
        self.move_to(shape, None)
    }

    /// Puts every settled number where it belongs once more, in case a spring was interrupted by
    /// the screen turning off.
    pub fn settle(&self) -> Result<()> {
        let now = Instant::now();
        for (animated, name) in self.values.borrow_mut().iter_mut().zip(NAMES) {
            if animated.settled(now) {
                let target = animated.target();
                drive(
                    &self.gfx.compositor,
                    &self.props,
                    name,
                    animated,
                    target,
                    None,
                    now,
                )?;
            }
        }
        Ok(())
    }

    /// Where the glass is right now according to the spring mirror.
    pub fn shape(&self, now: Instant) -> Shape {
        let values = self.values.borrow();
        let [x, y, w, h, r] = [0, 1, 2, 3, 4].map(|i| values[i].value(now));
        Shape {
            rect: rect(x, y, w, h),
            radius: r,
        }
    }

    /// Where the glass is heading.
    pub fn target(&self) -> Shape {
        let values = self.values.borrow();
        let [x, y, w, h, r] = [0, 1, 2, 3, 4].map(|i| values[i].target());
        Shape {
            rect: rect(x, y, w, h),
            radius: r,
        }
    }

    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|value| value.settled(now))
    }

    /// How long until no number is more than a pixel from its target.
    pub fn left(&self, now: Instant) -> Duration {
        self.values
            .borrow()
            .iter()
            .map(|value| value.left(now, 1.0))
            .max()
            .unwrap_or_default()
    }

    pub fn visible(&self) -> bool {
        self.visible.get()
    }

    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.root.SetIsVisible(true)
    }

    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.root.SetIsVisible(false)
    }

    pub fn set_opacity(&self, opacity: f32) -> Result<()> {
        self.root.SetOpacity(opacity.clamp(0.0, 1.0))
    }
}

fn expr(
    compositor: &Compositor,
    props: &CompositionPropertySet,
    text: &str,
) -> Result<ExpressionAnimation> {
    let animation = compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(text))?;
    animation.SetReferenceParameter(h!("g"), props)?;
    Ok(animation)
}

fn drive(
    compositor: &Compositor,
    props: &CompositionPropertySet,
    name: &HSTRING,
    animated: &mut Animated,
    target: f32,
    spring: Option<Spring>,
    now: Instant,
) -> Result<()> {
    let from = animated.value(now);
    let velocity = animated.go(now, target, spring);
    match spring {
        Some(spring) if !animated.settled(now) => {
            let animation = compositor.CreateSpringScalarAnimation()?;
            animation.SetDampingRatio(spring.zeta)?;
            animation.SetPeriod(time_span(spring.period()))?;
            animation.SetInitialValue(&single(from)?)?;
            animation.SetInitialVelocity(velocity)?;
            animation.SetFinalValue(&single(target)?)?;
            props.StartAnimation(name, &animation)
        }
        _ => {
            props.InsertScalar(name, target)?;
            put_scalar(props, name, target)
        }
    }
}

/// Sets a scalar at once through a one-millisecond animation, which reliably replaces any spring
/// that was running.
fn put_scalar(props: &CompositionPropertySet, name: &HSTRING, value: f32) -> Result<()> {
    let compositor = props.Compositor()?;
    let animation = compositor.CreateScalarKeyFrameAnimation()?;
    animation.InsertKeyFrame(0.0, value)?;
    animation.InsertKeyFrame(1.0, value)?;
    animation.SetDuration(TimeSpan { Duration: 10_000 })?;
    props.StartAnimation(name, &animation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use buddy_shapes::rgb;

    #[test]
    fn shadow_has_a_soft_edge_and_no_hard_square() {
        let n = 64u32;
        let pixels = shadow_pixels(n, 16.0, 10.0, 1.0);
        assert_eq!(pixels.len(), (n * n * 4) as usize);
        let alpha = |x: u32, y: u32| pixels[((y * n + x) * 4 + 3) as usize];
        assert!(alpha(n / 2, n / 2) > 0);
        assert_eq!(alpha(0, 0), 0);
        assert!(alpha(8, 8) < alpha(n / 2, n / 2));
    }

    #[test]
    fn immediate_move_reaches_target() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        let gfx = Gfx::new().expect("graphics");
        let glass = Glass::new(&gfx, (320.0, 150.0)).expect("glass");
        let style = GlassStyle::new(&gfx, Backdrop::Solid, 1.0, 0.5).expect("hard shadow");
        let palette = Palette::neutral(true);
        glass.style(&style, &palette).expect("style");
        let target = Shape::new(16.0, 20.0, 248.0, 36.0, 18.0);
        glass.set_shape(target).expect("move");
        assert_eq!(glass.target(), target);
        assert!(glass.settled(Instant::now()));
        glass.show().expect("show");
        assert!(glass.visible());
        // The reset of all styling works while a spring is in flight.
        let spring = Spring::new(18.0, 0.78);
        glass
            .move_to(Shape::new(36.0, 60.0, 320.0, 150.0, 26.0), Some(spring))
            .expect("spring");
        assert!(!glass.settled(Instant::now()));
        let _ = rgb(0x000000);
    }
}
