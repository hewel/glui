//! Gleam erases constructor names. Declaration order here defines the wire tags.
use serde::Serialize;

/// Mounted elements on a root-to-leaf path, including the root. Modifiers
/// describe their element; neither they nor fragment sites add an element.
pub const UI_DEPTH_LIMIT: usize = 128;
pub const STYLE_DEPTH_LIMIT: usize = 128;

// Built-in Gleam representations used by the SDK, not custom SDK types.
pub const TUPLE: u16 = 0;
pub const NIL: u16 = 0;
pub const OK: u16 = 0;
pub const ERROR_RESULT: u16 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Type {
    Parameter(usize),
    Named(&'static str, &'static str, &'static [Type]),
    Tuple(&'static [Type]),
    Function(&'static [Type], &'static Type),
}

#[derive(Debug, Serialize)]
pub struct Constructor {
    pub name: &'static str,
    pub tag: u16,
    pub fields: &'static [(Option<&'static str>, Type)],
}

impl Constructor {
    pub const fn arity(&self) -> usize {
        self.fields.len()
    }
}

#[derive(Debug, Serialize)]
pub struct Schema {
    pub module: &'static str,
    pub name: &'static str,
    pub parameters: usize,
    pub constructors: &'static [Constructor],
}

macro_rules! schema {
    ($($(#[$attr:meta])* $tag:ident: $module:literal, $name:literal, $params:literal {
        $($variant:ident($($(@ $label:literal)? $ty:expr),*)),+ $(,)?
    })+) => {
        $(
            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            $(#[$attr])*
            #[repr(u16)]
            pub enum $tag { $($variant),+ }
            impl $tag {
                pub const SCHEMA: Schema = Schema {
                    module: $module, name: $name, parameters: $params,
                    constructors: &[$(Constructor {
                        name: stringify!($variant), tag: Self::$variant as u16,
                        fields: &[$((schema!(@label $($label)?), $ty)),*],
                    }),+],
                };
                pub fn get(tag: u16) -> Option<Self> {
                    const TAGS: &[$tag] = &[$($tag::$variant),+];
                    TAGS.get(usize::from(tag)).copied()
                }
                pub fn decode(tag: u16, arity: usize) -> Option<Self> {
                    Self::get(tag).filter(|item| item.descriptor().arity() == arity)
                }
                pub fn descriptor(self) -> &'static Constructor {
                    &Self::SCHEMA.constructors[self as usize]
                }
            }
        )+
        pub const SCHEMAS: &[Schema] = &[$($tag::SCHEMA),+];
    };
    (@label) => { None };
    (@label $label:literal) => { Some($label) };
}

use Type::{Function, Named, Parameter, Tuple};
const MSG: Type = Parameter(0);
const STR: Type = Named("gleam", "String", &[]);
const BITS: Type = Named("gleam", "BitArray", &[]);
const INT: Type = Named("gleam", "Int", &[]);
const FLOAT: Type = Named("gleam", "Float", &[]);
const EASING: Type = Named("glui/motion", "Easing", &[]);
const TIMING: Type = Named("glui/motion", "Timing", &[]);
const MOTION_PROPERTY: Type = Named("glui/motion", "Property", &[]);
const VALUE: Type = Named("glui/motion", "Value", &[]);
const BOOL: Type = Named("gleam", "Bool", &[]);
const NODE: Type = Named("glui", "Node", &[MSG]);
const MOTION_PREFERENCE: Type = Named("glui", "MotionPreference", &[]);
const STYLE: Type = Named("glui/style", "Style", &[]);
const REVEAL_AXIS: Type = Named("glui/style", "RevealAxis", &[]);
const EFFECT: Type = Named("glui/effect", "Effect", &[MSG]);
const ERROR: Type = Named("glui/effect", "Error", &[]);
const SUB: Type = Named(
    "glui/internal/sub",
    "Subscription",
    &[MSG, Parameter(1), Parameter(2), Parameter(3)],
);
macro_rules! list {
    ($item:expr) => {
        Named("gleam", "List", &[$item])
    };
}
macro_rules! reply {
    ($ok:expr) => {
        Function(&[Named("gleam", "Result", &[$ok, ERROR])], &MSG)
    };
}
const UNIT_REPLY: Type = reply!(Named("gleam", "Nil", &[]));
const TEXT_REPLY: Type = reply!(STR);
const SQL_VALUES: Type = list!(Named("glui/effect", "SqlValue", &[]));
const HEADERS: Type = list!(Tuple(&[STR, STR]));

schema! {
    ViewTag: "glui", "Node", 1 {
        Column(list!(NODE)), Row(list!(NODE)), Text(STR), Button(STR),
        OnClick(NODE, MSG), Styled(NODE, list!(STYLE)),
        Input(STR, STR, Function(&[STR], &MSG), MSG),
        Keyed(list!(Tuple(&[STR, Function(&[], &NODE)]))),
        Decorated(NODE, Named("glui", "Attribute", &[])),
        Handle(NODE, STR, BOOL, Function(&[STR], &Tuple(&[MSG, BOOL]))),
        Surface(STR, STR, BITS),
        WithLifecycle(NODE, Named("glui", "Lifecycle", &[MSG]))
    }
    MotionPreferenceTag: "glui", "MotionPreference", 0 { RespectSystem(), ForceReduced() }
    LifecycleTag: "glui", "Lifecycle", 1 {
        Shown(@"generation" INT, @"preference" MOTION_PREFERENCE),
        Leaving(@"generation" INT, @"preference" MOTION_PREFERENCE, @"on_complete" Function(&[INT], &MSG))
    }
    Attribute: "glui", "Attribute", 0 { Attribute(STR, STR) }
    Utility: "glui/style", "Style", 0 {
        Padding(INT), Gap(INT), Width(INT), Height(INT), Radius(INT), TextSize(INT),
        TextColor(INT), Background(INT), Hover(list!(STYLE)), Start(),
        Property(STR, INT, INT, INT, INT), Token(STR, INT), ColorToken(STR, STR),
        Rule(STR, INT, list!(STYLE)), Tint(STR, STR, INT, INT, INT), TokenRgba(STR, INT),
        Outset(INT, INT, INT, INT, INT), Contact(INT, INT, INT, INT, INT),
        InsetShadow(INT, INT, INT, INT, INT),
        Transitions(list!(MOTION_PROPERTY), TIMING), TransitionDelay(list!(MOTION_PROPERTY), INT),
        TransformOrigin(Named("glui/style", "Origin", &[])),
        EnterFrom(list!(VALUE), TIMING), ExitTo(list!(VALUE), TIMING),
        Animate(Named("glui/motion", "Clip", &[]), Named("glui/motion", "Playback", &[])),
        Flip(TIMING), Reveal(BOOL, REVEAL_AXIS, TIMING), Collapse(BOOL, TIMING)
    }
    RevealAxisTag: "glui/style", "RevealAxis", 0 {
        Vertical(), Horizontal()
    }
    OriginTag: "glui/style", "Origin", 0 {
        OriginPercent(@"x" INT, @"y" INT), OriginPx(@"x" INT, @"y" INT), AnchorOrigin()
    }
    MotionValueTag: "glui/motion", "Value", 0 {
        SetOpacity(INT), SetTranslate(INT, INT), SetTranslateInline(INT), SetRotate(INT),
        SetScale(INT), SetBgRgba(INT), SetBgToken(STR), SetTextRgba(INT), SetTextToken(STR),
        SetBorderRgba(INT), SetBorderToken(STR), SetInnerBorderRgba(INT), SetInnerBorderToken(STR),
        SetTranslatePercent(INT, INT), SetTranslateInlinePercent(INT)
    }
    MotionStepTag: "glui/motion", "Step", 0 {
        Step(@"to" list!(VALUE), @"over" TIMING)
    }
    MotionClipTag: "glui/motion", "Clip", 0 {
        Clip(@"from" list!(VALUE), @"steps" list!(Named("glui/motion", "Step", &[])))
    }
    MotionPlaybackTag: "glui/motion", "Playback", 0 {
        Once(@"run" INT), DecorativeLoop()
    }
    EasingTag: "glui/motion", "Easing", 0 {
        Linear(), EaseIn(), EaseOut(), EaseInOut(),
        CubicBezier(@"x1" FLOAT, @"y1" FLOAT, @"x2" FLOAT, @"y2" FLOAT)
    }
    TimingTag: "glui/motion", "Timing", 0 {
        Tween(@"milliseconds" INT, @"easing" EASING), Spring(@"milliseconds" INT)
    }
    #[derive(PartialOrd, Ord, Hash, Serialize, serde::Deserialize)]
    MotionPropertyTag: "glui/motion", "Property", 0 {
        Opacity(), Translate(), Rotate(), Scale(), Background(), TextColor(), BorderColor(), InnerBorderColor()
    }
    Effect: "glui/effect", "Effect", 1 {
        None(), Batch(list!(EFFECT)), Sequence(list!(EFFECT)), Named(STR, EFFECT),
        Cancel(STR), Send(MSG), After(INT, MSG), Focus(STR),
        Http(Named("glui/effect", "Request", &[]), reply!(Named("glui/effect", "Response", &[]))),
        Read(STR, TEXT_REPLY), Persist(STR, STR, UNIT_REPLY), Remove(STR, UNIT_REPLY),
        ReadFile(STR, TEXT_REPLY), WriteFile(STR, STR, UNIT_REPLY), RemoveFile(STR, UNIT_REPLY),
        ReadClipboard(TEXT_REPLY), WriteClipboard(STR, UNIT_REPLY), Window(STR, STR),
        ListFiles(STR, reply!(list!(Named("glui/effect", "FileEntry", &[])))),
        CreateFile(STR, STR, UNIT_REPLY), MakeDirectory(STR, UNIT_REPLY), RemoveDirectory(STR, UNIT_REPLY),
        DbExecute(STR, STR, SQL_VALUES, reply!(INT)), DbQuery(STR, STR, SQL_VALUES, reply!(list!(SQL_VALUES))),
        DbPage(STR, STR, INT, INT, reply!(Named("glui/effect", "Page", &[]))),
        Notify(STR, STR, UNIT_REPLY), PickFile(TEXT_REPLY), OpenLink(STR, UNIT_REPLY),
        Markdown(STR, TEXT_REPLY), Scope(STR, EFFECT), CancelScope(STR),
        Host(STR, STR, STR, TEXT_REPLY), Sidecar(STR, STR, INT, TEXT_REPLY),
        HttpWithRedirects(Named("glui/effect", "Request", &[]), Named("glui/effect", "RedirectPolicy", &[]),
            reply!(Named("glui/effect", "Response", &[]))),
        HttpStream(Named("glui/effect", "Request", &[]), Named("glui/effect", "RedirectPolicy", &[]),
            Named("glui/effect", "StreamFormat", &[]), Function(&[Named("glui/effect", "StreamEvent", &[])], &MSG)),
        Download(Named("glui/effect", "Request", &[]), Named("glui/effect", "RedirectPolicy", &[]),
            STR, BOOL, Function(&[Named("glui/effect", "TransferEvent", &[])], &MSG)),
        Upload(Named("glui/effect", "Request", &[]), Named("glui/effect", "RedirectPolicy", &[]),
            STR, Function(&[Named("glui/effect", "TransferEvent", &[])], &MSG)),
        ScrollTo(STR, INT, INT), ScrollIntoView(STR),
        HostBytes(STR, STR, BITS, reply!(BITS))
    }
    RedirectPolicy: "glui/effect", "RedirectPolicy", 0 {
        Manual(), SameOrigin(INT), Follow(INT)
    }
    Request: "glui/effect", "Request", 0 {
        Request(@"method" STR, @"url" STR, @"headers" HEADERS, @"body" STR, @"timeout_ms" INT)
    }
    Response: "glui/effect", "Response", 0 {
        Response(@"status" INT, @"headers" HEADERS, @"body" STR)
    }
    FileEntry: "glui/effect", "FileEntry", 0 {
        FileEntry(@"name" STR, @"is_directory" BOOL, @"size" INT)
    }
    Page: "glui/effect", "Page", 0 {
        Page(@"columns" list!(STR), @"rows" list!(SQL_VALUES), @"has_more" BOOL)
    }
    SqlValue: "glui/effect", "SqlValue", 0 {
        SqlNull(), SqlInt(INT), SqlFloat(Named("gleam", "Float", &[])), SqlText(STR), SqlBlob(STR)
    }
    Error: "glui/effect", "Error", 0 {
        NotFound(), InvalidPath(), PermissionDenied(), Timeout(), Network(STR), Io(STR),
        Clipboard(STR), InvalidRequest(STR), AlreadyExists(), Database(STR), Platform(STR)
    }
    Subscription: "glui/internal/sub", "Subscription", 4 {
        None(), Batch(list!(SUB)), Every(INT, Function(&[INT], &MSG)), File(STR, Function(&[STR], &MSG)),
        Resize(Function(&[INT, INT], &MSG)), Focus(Function(&[BOOL], &MSG)), Key(STR, MSG),
        Keys(Function(&[STR], &MSG)), Background(Function(&[BOOL], &MSG)), Open(MSG), Close(MSG),
        Theme(Function(&[STR], &MSG)), Platform(STR, Function(&[STR], &MSG)), Frame(Function(&[INT], &MSG)),
        Scope(STR, SUB), WindowMessage(STR, Function(&[STR, STR], &MSG)),
        Sse(STR, Parameter(1), Function(&[Parameter(2)], &MSG)),
        Host(STR, STR, BITS, Function(&[Parameter(3)], &MSG))
    }
    StreamFormat: "glui/effect", "StreamFormat", 0 { Text(), Sse() }
    StreamEvent: "glui/effect", "StreamEvent", 0 {
        StreamConnected(@"status" INT, @"headers" HEADERS), StreamText(STR),
        ServerEvent(@"id" STR, @"event" STR, @"data" STR), StreamCompleted(), StreamFailed(ERROR)
    }
    TransferEvent: "glui/effect", "TransferEvent", 0 {
        TransferProgress(@"transferred" INT, @"total" INT),
        TransferCompleted(@"status" INT, @"headers" HEADERS, @"bytes" INT), TransferFailed(ERROR)
    }
    EventSource: "glui/subscription", "EventSource", 0 {
        EventSource(@"url" STR, @"headers" HEADERS, @"redirects" Named("glui/effect", "RedirectPolicy", &[]),
            @"last_event_id" STR, @"reconnect_ms" INT)
    }
    SseEvent: "glui/subscription", "SseEvent", 0 {
        SseConnected(@"status" INT, @"headers" HEADERS),
        SseMessage(@"id" STR, @"event" STR, @"data" STR),
        SseReconnecting(@"after_ms" INT, @"error" ERROR), SseStopped(ERROR)
    }
    HostEvent: "glui/subscription", "HostEvent", 0 {
        Ready(), Data(BITS), Gap(INT), End(), Failed(ERROR)
    }
}

/// Stable drift detector, not an authentication mechanism. Bincode's fixed
/// little-endian encoding includes field labels, nested types and wire order.
pub fn fingerprint() -> u32 {
    crc32fast::hash(&bincode::serialize(SCHEMAS).expect("static ABI schema"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn tags_are_contiguous_and_unique() {
        let mut types = HashSet::new();
        for schema in SCHEMAS {
            assert!(types.insert((schema.module, schema.name)));
            let mut names = HashSet::new();
            for (index, constructor) in schema.constructors.iter().enumerate() {
                assert_eq!(usize::from(constructor.tag), index);
                assert!(names.insert(constructor.name));
            }
        }
    }

    #[test]
    fn unknown_tags_are_rejected() {
        assert_eq!(
            ViewTag::get(ViewTag::SCHEMA.constructors.len() as u16),
            None
        );
        assert_eq!(Effect::get(u16::MAX), None);
        assert_eq!(ViewTag::decode(ViewTag::Styled as u16, 1), None);
        assert_eq!(Effect::decode(Effect::DbPage as u16, 4), None);
        assert_eq!(Utility::decode(Utility::Start as u16, 1), None);
    }

    #[test]
    fn stable_schema() {
        assert_eq!(ViewTag::WithLifecycle as u16, 11);
        assert_eq!(Utility::Flip as u16, 25);
        assert_eq!(Utility::Reveal as u16, 26);
        assert_eq!(Utility::Collapse as u16, 27);
        assert_eq!(fingerprint(), 1_945_520_835);
    }
}
