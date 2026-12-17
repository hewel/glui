use crate::app::style::Resolved;
use glui_bytecode::MotionProperty;
use peniko::Color;

#[derive(Default, PartialEq)]
pub(crate) struct PresentationOverride {
    // Delayed tracks and held exit endpoints have samples but aren't moving.
    pub(super) active: u8,
    pub opacity: Option<f32>,
    pub translate: Option<(f32, f32)>,
    pub translate_percent: Option<(f32, f32)>,
    pub flip: Option<(f32, f32)>,
    pub reveal: Option<(glui_bytecode::RevealAxisSpec, f32)>,
    pub rotate: Option<f32>,
    pub scale: Option<f32>,
    pub background: Option<Color>,
    pub ink: Option<Color>,
    pub border_colors: Option<[Option<Color>; 4]>,
    pub inner_border_colors: Option<[Option<Color>; 4]>,
}

impl PresentationOverride {
    const TRANSLATE: u8 = 1 << MotionProperty::Translate.index();
    const GENERAL: u8 =
        (1 << MotionProperty::Rotate.index()) | (1 << MotionProperty::Scale.index());

    pub(super) fn motion(&self) -> crate::app::paint::list::MotionHint {
        use crate::app::paint::list::MotionHint::*;
        if self.active & Self::GENERAL != 0 {
            GeneralTransform
        } else if self.active & Self::TRANSLATE != 0 || self.flip.is_some() {
            PureTranslate
        } else {
            Static
        }
    }

    pub(super) fn transforms(&self) -> bool {
        self.active & (Self::TRANSLATE | Self::GENERAL) != 0
    }

    pub(super) fn paints(&self) -> bool {
        self.active & !(Self::TRANSLATE | Self::GENERAL) != 0
    }

    pub(super) fn clear(&mut self, property: MotionProperty) {
        use MotionProperty::*;
        self.active &= !(1 << property.index());
        match property {
            Opacity => self.opacity = None,
            Translate => {
                self.translate = None;
                self.translate_percent = None;
            }
            Rotate => self.rotate = None,
            Scale => self.scale = None,
            Background => self.background = None,
            TextColor => self.ink = None,
            BorderColor => self.border_colors = None,
            InnerBorderColor => self.inner_border_colors = None,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Presented<'a> {
    pub style: &'a Resolved,
    pub overrides: Option<&'a PresentationOverride>,
    pub clip: Option<&'a PresentationOverride>,
}

impl Presented<'_> {
    fn get<T>(self, read: impl Fn(&PresentationOverride) -> Option<T>) -> Option<T> {
        self.clip
            .and_then(&read)
            .or_else(|| self.overrides.and_then(read))
    }

    pub fn ink_override(self) -> Option<Color> {
        self.get(|p| p.ink)
    }

    pub fn opacity(self) -> Option<f32> {
        self.get(|p| p.opacity).or(self.style.opacity)
    }
    pub fn flip(self) -> (f32, f32) {
        self.overrides.and_then(|p| p.flip).unwrap_or_default()
    }
    pub fn translate(self) -> (f32, f32) {
        self.get(|p| p.translate).unwrap_or(self.style.translate)
    }
    pub fn translate_percent(self) -> (f32, f32) {
        self.get(|p| p.translate_percent)
            .unwrap_or(self.style.translate_percent)
    }
    pub fn rotate(self) -> f32 {
        self.get(|p| p.rotate).unwrap_or(self.style.rotate)
    }
    pub fn scale(self) -> Option<f32> {
        self.get(|p| p.scale).or(self.style.scale)
    }
    pub fn bg(self) -> Option<Color> {
        self.get(|p| p.background).or(self.style.bg)
    }
    pub fn border_colors(self) -> [Option<Color>; 4] {
        self.get(|p| p.border_colors)
            .unwrap_or(self.style.border_colors)
    }
    pub fn inner_border_colors(self) -> [Option<Color>; 4] {
        self.get(|p| p.inner_border_colors)
            .unwrap_or_else(|| self.style.inner_border_colors())
    }
}
