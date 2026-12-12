use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct Window {
    pub title: String,
    pub width: u16,
    pub height: u16,
}

/// Static sites are in preorder. Each fragment is an isolated mount point:
/// only that slot's dependencies can replace its subtree.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Template {
    pub sites: Vec<Site>,
    pub styles: Vec<Style>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Site {
    pub parent: Option<usize>,
    pub content: Content,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Content {
    Element {
        kind: Kind,
        style: usize,
        text: String,
        placeholder: String,
        binding: Option<usize>,
        click: Option<usize>,
        input: Option<usize>,
    },
    Fragment(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Column,
    Row,
    Button,
    Text,
    Input,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Style {
    pub bg: Option<u32>,
    pub hover_bg: Option<u32>,
    pub color: Option<u32>,
    pub size: Option<u16>,
    pub padding: u16,
    pub gap: u16,
    pub radius: u16,
    pub width: Option<u16>,
    pub height: Option<u16>,
    pub start: bool,
}

// Gleam erases constructor names. Check this ABI at link time before relying
// on the numeric tags in values returned by a component.
macro_rules! tags {
    ($name:ident { $($variant:ident: $arity:literal),+ }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const ABI: &'static [(&'static str, usize)] = &[$((stringify!($variant), $arity)),+];

            pub fn get(index: u16) -> Option<Self> {
                [$(Self::$variant),+].get(usize::from(index)).copied()
            }
        }
    };
}

tags!(ViewTag {
    Column: 1,
    Row: 1,
    Text: 1,
    Button: 1,
    OnClick: 2,
    Styled: 2,
    Input: 4,
    Keyed: 1
});
tags!(Utility {
    Padding: 1,
    Gap: 1,
    Width: 1,
    Height: 1,
    Radius: 1,
    TextSize: 1,
    TextColor: 1,
    Background: 1,
    Hover: 1,
    Start: 0
});

impl Style {
    /// Both the static folder and dynamic component evaluator use logical pixels.
    pub fn apply(&mut self, utility: Utility, value: i64, hover: bool) -> Result<(), &'static str> {
        let bounded = |max| {
            if (0..=max).contains(&value) {
                Ok(value as u32)
            } else {
                Err("Native style value is out of range.")
            }
        };
        match (hover, utility) {
            (true, Utility::Background) => self.hover_bg = Some(bounded(0xffffff)?),
            (false, Utility::Background) => self.bg = Some(bounded(0xffffff)?),
            (false, Utility::TextColor) => self.color = Some(bounded(0xffffff)?),
            (false, Utility::Padding) => self.padding = bounded(4096)? as u16,
            (false, Utility::Gap) => self.gap = bounded(4096)? as u16,
            (false, Utility::Width) => self.width = Some(bounded(4096)? as u16),
            (false, Utility::Height) => self.height = Some(bounded(4096)? as u16),
            (false, Utility::Radius) => self.radius = bounded(4096)? as u16,
            (false, Utility::TextSize) => self.size = Some(bounded(512)? as u16),
            (false, Utility::Start) => self.start = true,
            _ => return Err("Only bg is supported in hover."),
        }
        Ok(())
    }
}
