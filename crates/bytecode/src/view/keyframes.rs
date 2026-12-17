use super::*;
use crate::abi::{
    MotionClipTag, MotionPlaybackTag, MotionStepTag, MotionValueTag, OriginTag, RevealAxisTag,
};
use std::sync::Arc;

const INVALID: &str = "Invalid motion declaration.";
const MAX_STEPS: usize = 128;
const TOO_MANY: &str = "A clip may have at most 128 steps.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OriginSpec {
    Percent(i16, i16),
    Px(i16, i16),
    Anchor,
}

impl Default for OriginSpec {
    fn default() -> Self {
        Self::Percent(50, 50)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyValueSpec {
    Opacity(u8),
    Translate(i16, i16),
    TranslateInline(i16),
    Rotate(i16),
    Scale(u16),
    BgRgba(u32),
    BgToken(String),
    TextRgba(u32),
    TextToken(String),
    BorderRgba(u32),
    BorderToken(String),
    InnerBorderRgba(u32),
    InnerBorderToken(String),
    TranslatePercent(i16, i16),
    TranslateInlinePercent(i16),
}

impl KeyValueSpec {
    pub fn property(&self) -> MotionProperty {
        use KeyValueSpec::*;
        match self {
            Opacity(_) => MotionProperty::Opacity,
            Translate(..)
            | TranslateInline(_)
            | TranslatePercent(..)
            | TranslateInlinePercent(_) => MotionProperty::Translate,
            Rotate(_) => MotionProperty::Rotate,
            Scale(_) => MotionProperty::Scale,
            BgRgba(_) | BgToken(_) => MotionProperty::Background,
            TextRgba(_) | TextToken(_) => MotionProperty::TextColor,
            BorderRgba(_) | BorderToken(_) => MotionProperty::BorderColor,
            InnerBorderRgba(_) | InnerBorderToken(_) => MotionProperty::InnerBorderColor,
        }
    }

    pub fn valid(&self) -> bool {
        use KeyValueSpec::*;
        match *self {
            Opacity(v) => v <= 100,
            Scale(v) => v <= 1000,
            Translate(x, y) | TranslatePercent(x, y) => x != i16::MIN && y != i16::MIN,
            Rotate(v) | TranslateInline(v) | TranslateInlinePercent(v) => v != i16::MIN,
            _ => true,
        }
    }

    pub fn text_bytes(&self) -> usize {
        use KeyValueSpec::*;
        match self {
            BgToken(s) | TextToken(s) | BorderToken(s) | InnerBorderToken(s) => s.len(),
            _ => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyframeStep {
    pub timing: TimingSpec,
    #[serde(deserialize_with = "decode::vec")]
    pub values: Vec<KeyValueSpec>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyframeClip {
    #[serde(deserialize_with = "decode::vec")]
    pub initial: Vec<KeyValueSpec>,
    #[serde(deserialize_with = "decode::vec")]
    pub steps: Vec<KeyframeStep>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ClipRef {
    Static(u32),
    #[serde(skip)]
    Shared(Arc<KeyframeClip>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlaybackSpec {
    Once(i64),
    DecorativeLoop,
}

impl PlaybackSpec {
    pub fn validate(self, duration: u32) -> Result<(), &'static str> {
        if self == Self::DecorativeLoop && duration == 0 {
            return Err("DecorativeLoop requires a positive duration.");
        }
        Ok(())
    }
}

impl KeyframeClip {
    pub fn validate(&self) -> Result<u32, &'static str> {
        fn stop(values: &[KeyValueSpec]) -> Result<(), &'static str> {
            let mut seen = [false; MotionProperty::COUNT];
            for value in values {
                if !value.valid() || std::mem::replace(&mut seen[value.property().index()], true) {
                    return Err(INVALID);
                }
            }
            Ok(())
        }
        if self.steps.len() > MAX_STEPS {
            return Err(TOO_MANY);
        }
        stop(&self.initial)?;
        let mut total = 0u32;
        for step in &self.steps {
            stop(&step.values)?;
            if !step.timing.valid() {
                return Err(INVALID);
            }
            total = total
                .checked_add(step.timing.duration_ms())
                .ok_or("Clip duration overflow.")?;
        }
        Ok(total)
    }
}

fn number<T: TryFrom<i64>>(v: &impl MotionValue) -> Result<T, &'static str> {
    T::try_from(v.integer().ok_or(INVALID)?).map_err(|_| RANGE)
}

// Charge every input, including overwritten values, before copying token text.
fn values(
    v: &impl MotionValue,
    charge: &mut impl FnMut(usize, usize) -> Result<(), &'static str>,
) -> Result<Vec<KeyValueSpec>, &'static str> {
    use KeyValueSpec::*;
    use MotionValueTag::*;
    let items = v.items().ok_or(INVALID)?;
    charge(items.len(), 0)?;
    let mut out = Vec::with_capacity(items.len().min(MotionProperty::COUNT));
    for item in items {
        let (tag, fields) = item.record().ok_or(INVALID)?;
        let kind = MotionValueTag::decode(tag, fields.len()).ok_or(INVALID)?;
        let a = &fields[0];
        let mut token = || {
            let name = a.name().ok_or(INVALID)?;
            charge(name.len().div_ceil(64), name.len())?;
            Ok::<_, &'static str>(name.to_owned())
        };
        let value = match kind {
            SetOpacity => Opacity(number(a)?),
            SetScale => Scale(number(a)?),
            SetTranslate => Translate(number(a)?, number(&fields[1])?),
            SetTranslateInline => TranslateInline(number(a)?),
            SetTranslatePercent => TranslatePercent(number(a)?, number(&fields[1])?),
            SetTranslateInlinePercent => TranslateInlinePercent(number(a)?),
            SetRotate => Rotate(number(a)?),
            SetBgRgba => BgRgba(number(a)?),
            SetBgToken => BgToken(token()?),
            SetTextRgba => TextRgba(number(a)?),
            SetTextToken => TextToken(token()?),
            SetBorderRgba => BorderRgba(number(a)?),
            SetBorderToken => BorderToken(token()?),
            SetInnerBorderRgba => InnerBorderRgba(number(a)?),
            SetInnerBorderToken => InnerBorderToken(token()?),
        };
        if !value.valid() {
            return Err(RANGE);
        }
        match out.binary_search_by_key(&value.property(), KeyValueSpec::property) {
            Ok(i) => out[i] = value,
            Err(i) => out.insert(i, value),
        }
    }
    Ok(out)
}

impl Style {
    pub fn push_motion<V: MotionValue>(
        &mut self,
        rule: StyleRule,
        kind: Utility,
        fields: &[V],
        mut charge: impl FnMut(usize, usize) -> Result<(), &'static str>,
    ) -> Result<(), &'static str> {
        let value = match (kind, fields) {
            (Utility::TransformOrigin, [origin]) => {
                let (tag, f) = origin.record().ok_or(INVALID)?;
                StyleValue::TransformOrigin(
                    match OriginTag::decode(tag, f.len()).ok_or(INVALID)? {
                        OriginTag::OriginPercent => {
                            OriginSpec::Percent(number(&f[0])?, number(&f[1])?)
                        }
                        OriginTag::OriginPx => OriginSpec::Px(number(&f[0])?, number(&f[1])?),
                        OriginTag::AnchorOrigin => OriginSpec::Anchor,
                    },
                )
            }
            (Utility::EnterFrom | Utility::ExitTo, [stop, timing]) => {
                let timing = TimingSpec::decode(timing)?;
                for value in values(stop, &mut charge)? {
                    charge(self.declarations.len(), 0)?;
                    self.push(
                        rule,
                        if kind == Utility::EnterFrom {
                            StyleValue::EnterFrom(value, timing)
                        } else {
                            StyleValue::ExitTo(value, timing)
                        },
                    );
                }
                return Ok(());
            }
            (Utility::Flip, [timing]) => StyleValue::Flip(TimingSpec::decode(timing)?),
            (Utility::Reveal, [open, axis, timing]) => {
                let (tag, fields) = axis.record().ok_or(INVALID)?;
                let axis = match RevealAxisTag::decode(tag, fields.len()).ok_or(INVALID)? {
                    RevealAxisTag::Vertical => RevealAxisSpec::Vertical,
                    RevealAxisTag::Horizontal => RevealAxisSpec::Horizontal,
                };
                StyleValue::Reveal(
                    open.boolean().ok_or(INVALID)?,
                    axis,
                    TimingSpec::decode(timing)?,
                )
            }
            (Utility::Collapse, [open, timing]) => {
                StyleValue::Collapse(open.boolean().ok_or(INVALID)?, TimingSpec::decode(timing)?)
            }
            (Utility::Animate, [clip, mode]) => {
                let (tag, f) = mode.record().ok_or(INVALID)?;
                let mode = match MotionPlaybackTag::decode(tag, f.len()).ok_or(INVALID)? {
                    MotionPlaybackTag::Once => PlaybackSpec::Once(number(&f[0])?),
                    MotionPlaybackTag::DecorativeLoop => PlaybackSpec::DecorativeLoop,
                };
                let (tag, f) = clip.record().ok_or(INVALID)?;
                MotionClipTag::decode(tag, f.len()).ok_or(INVALID)?;
                let items = f[1].items().ok_or(INVALID)?;
                if items.len() > MAX_STEPS {
                    return Err(TOO_MANY);
                }
                charge(items.len(), 0)?;
                let initial = values(&f[0], &mut charge)?;
                let mut steps = Vec::with_capacity(items.len());
                for step in items {
                    let (tag, f) = step.record().ok_or(INVALID)?;
                    MotionStepTag::decode(tag, f.len()).ok_or(INVALID)?;
                    steps.push(KeyframeStep {
                        timing: TimingSpec::decode(&f[1])?,
                        values: values(&f[0], &mut charge)?,
                    });
                }
                let clip = KeyframeClip { initial, steps };
                mode.validate(clip.validate()?)?;
                StyleValue::Animation(ClipRef::Shared(Arc::new(clip)), mode)
            }
            _ => return Err(INVALID),
        };
        charge(self.declarations.len(), 0)?;
        self.push(rule, value);
        Ok(())
    }
}
