use crate::time::{Duration, Instant};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc::{self, Receiver, Sender},
    },
};

use accesskit::{
    Action, ActionData, ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler,
    HasPopup, Invalid, Live, Node as Semantic, NodeId as SemanticId, Rect, Role, ScrollUnit,
    SortDirection, TextDirection, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use anyhow::Result;
use kurbo::Vec2;
use winit::window::Window;

use super::{
    App, Kind, Node, NodeId, Scene,
    events::{CheckState, ExtraAttributes, Orientation, Popup, SortMode},
    input::{
        self, Input,
        focus::{can_activate, can_focus},
    },
};

mod platform;
mod surfaces;
use surfaces::Synthetic;
pub(super) mod preferences;
mod text;
pub(super) use preferences::is_rtl;

// Runtime IDs grow from zero and survive keyed scene updates. The synthetic
// window root survives even when a hot reload replaces all application nodes.
const ROOT: SemanticId = SemanticId(u64::MAX);
const INACTIVE: u8 = 0;
const INITIAL: u8 = 1;
const ACTIVE: u8 = 2;

type Wake = Arc<dyn Fn() + Send + Sync>;

struct Activate(Arc<AtomicU8>, Wake);

impl ActivationHandler for Activate {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.store(INITIAL, Ordering::Relaxed);
        (self.1)();
        // Never ask the VM or block for a UI-thread reply from an AT callback.
        None
    }
}

struct Deactivate(Arc<AtomicU8>, Wake);

impl DeactivationHandler for Deactivate {
    fn deactivate_accessibility(&mut self) {
        self.0.store(INACTIVE, Ordering::Relaxed);
        (self.1)();
    }
}

struct Requests(Sender<ActionRequest>, Wake);

impl ActionHandler for Requests {
    fn do_action(&mut self, request: ActionRequest) {
        if self.0.send(request).is_ok() {
            (self.1)();
        }
    }
}

pub(super) struct Bridge {
    native: platform::Platform,
    state: Arc<AtomicU8>,
    requests: Receiver<ActionRequest>,
    published: Published,
    runs: text::Runs,
}

const LIVE_THROTTLE: Duration = Duration::from_millis(250);

#[derive(Default)]
struct Published {
    nodes: HashMap<SemanticId, Semantic>,
    polite_until: HashMap<SemanticId, Instant>,
    pending_flush: Option<Instant>,
}

impl Published {
    fn diff(&mut self, snapshot: Snapshot, initial: bool, now: Instant) -> TreeUpdate {
        self.pending_flush = None;
        let mut next = HashMap::with_capacity(snapshot.nodes.len());
        let mut nodes = Vec::new();
        let mut defer_runs = false;
        for (id, node) in snapshot.nodes {
            // build appends text runs directly after their editor. Publish its
            // value, selection and runs together so offsets always agree.
            defer_runs &= node.role() == Role::TextRun;
            let previous = self.nodes.remove(&id);
            if !initial && let Some(old) = previous {
                if defer_runs || old == node {
                    next.insert(id, old);
                    continue;
                }
                // Never defer structural changes: an omitted child may now be private.
                if node.live() == Some(Live::Polite)
                    && old.live() == node.live()
                    && old.role() == node.role()
                    && old.is_live_atomic() == node.is_live_atomic()
                    && old.children() == node.children()
                    && old.is_disabled() == node.is_disabled()
                    && (old.label() != node.label()
                        || old.description() != node.description()
                        || old.value() != node.value()
                        || old.numeric_value() != node.numeric_value())
                    && let Some(&due) = self.polite_until.get(&id)
                    && now < due
                {
                    self.pending_flush = Some(self.pending_flush.map_or(due, |at| at.min(due)));
                    defer_runs = true;
                    next.insert(id, old);
                    continue;
                }
            }
            if node.live() == Some(Live::Polite) {
                self.polite_until.insert(id, now + LIVE_THROTTLE);
            }
            next.insert(id, node.clone());
            nodes.push((id, node));
        }
        self.polite_until
            .retain(|id, _| next.get(id).and_then(Semantic::live) == Some(Live::Polite));
        self.nodes = next;
        TreeUpdate {
            nodes,
            tree: initial.then(tree_info),
            tree_id: TreeId::ROOT,
            focus: snapshot.focus,
        }
    }
}

pub(super) struct PendingAction {
    virtual_target: Option<(crate::MountToken, u64)>,
    request: ActionRequest,
    selection: Option<(usize, usize, String)>,
}

impl Bridge {
    /// Install before the window is visible and destroy before the native view.
    pub(super) fn new(window: &dyn Window, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (tx, requests) = mpsc::channel();
        let state = Arc::new(AtomicU8::new(INACTIVE));
        let wake: Wake = Arc::new(wake);
        let native = platform::Platform::new(
            window,
            Activate(Arc::clone(&state), Arc::clone(&wake)),
            Requests(tx, Arc::clone(&wake)),
            Deactivate(Arc::clone(&state), wake),
        );
        let mut bridge = Self {
            native,
            state,
            requests,
            published: Published::default(),
            runs: text::Runs::default(),
        };
        bridge.focused(window.has_focus());
        bridge
    }

    pub(super) fn remount(&mut self) {
        self.runs.reset();
        self.published = Published::default();
        for _ in self.requests.try_iter() {}
    }

    pub(super) fn position(&mut self, window: &dyn Window) {
        self.native.position(window);
    }

    pub(super) fn focused(&mut self, focused: bool) {
        self.native.focused(focused);
    }

    pub(super) fn needs_sync(&self) -> bool {
        match self.state.load(Ordering::Relaxed) {
            INITIAL => true,
            INACTIVE => !self.published.nodes.is_empty(),
            _ => false,
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.published.pending_flush
    }

    pub(super) fn sync(&mut self, app: &App, window: &dyn Window) {
        let size = window.surface_size();
        self.native.size(window, size);
        if self.state.load(Ordering::Relaxed) == INACTIVE {
            self.published = Published::default();
            self.runs.reset();
            return;
        }
        // AppKit converts view-relative points itself. UIA and AT-SPI take pixels.
        let unit = if cfg!(target_os = "macos") {
            window.scale_factor()
        } else {
            1.0
        };
        self.native.update(|| {
            let initial = self.state.swap(ACTIVE, Ordering::Relaxed) == INITIAL;
            self.runs.prune(&app.scene);
            let mut snapshot = build(
                &app.scene,
                &app.painter,
                &app.title,
                app.focused,
                Rect::new(
                    0.0,
                    0.0,
                    f64::from(size.width) / unit,
                    f64::from(size.height) / unit,
                ),
                unit,
                &mut self.runs,
            );
            self.runs.synthetic.attach(app, &mut snapshot, unit);
            self.published.diff(snapshot, initial, Instant::now())
        });
    }

    pub(super) fn requests(&self) -> impl Iterator<Item = PendingAction> + '_ {
        self.requests.try_iter().filter_map(|request| {
            if request.target_tree != TreeId::ROOT {
                return None;
            }
            let node = self.published.nodes.get(&request.target_node)?;
            if !node.supports_action(request.action) {
                return None;
            }
            let selection = if let Some(ActionData::SetTextSelection(selection)) = &request.data {
                let (anchor, caret) =
                    text::resolve(&self.published.nodes, request.target_node, *selection)?;
                Some((anchor, caret, node.value()?.to_owned()))
            } else {
                None
            };
            let virtual_target = self.runs.synthetic.target(request.target_node);
            Some(PendingAction {
                request,
                selection,
                virtual_target,
            })
        })
    }
}

fn tree_info() -> TreeInfo {
    let mut tree = TreeInfo::new(ROOT);
    tree.toolkit_name = Some("Glui".into());
    tree.toolkit_version = Some(env!("CARGO_PKG_VERSION").into());
    tree
}

/// Full logical-pixel tree for a prepared headless frame, without a native bridge.
pub(super) fn snapshot(app: &App) -> TreeUpdate {
    let mut runs = text::Runs::default();
    let mut snapshot = build(
        &app.scene,
        &app.painter,
        &app.title,
        app.focused,
        Rect::new(0., 0., app.size.0.into(), app.size.1.into()),
        1.,
        &mut runs,
    );
    runs.synthetic.attach(app, &mut snapshot, 1.);
    TreeUpdate {
        nodes: snapshot.nodes,
        tree: Some(tree_info()),
        tree_id: TreeId::ROOT,
        focus: snapshot.focus,
    }
}

pub(super) fn query(
    tree: &TreeUpdate,
    matches: impl Fn(&Semantic, bool) -> bool,
) -> impl Iterator<Item = (SemanticId, &Semantic)> {
    tree.nodes
        .iter()
        .filter_map(move |(id, node)| matches(node, *id == tree.focus).then_some((*id, node)))
}

struct Snapshot {
    nodes: Vec<(SemanticId, Semantic)>,
    focus: SemanticId,
}

#[derive(Clone, Copy)]
struct Context<'a> {
    parent: usize,
    locale: &'a str,
    rtl: bool,
    hidden: bool,
    password: bool,
    disabled: bool,
    in_modal: bool,
}

fn build(
    scene: &Scene,
    painter: &super::paint::Painter,
    title: &str,
    focused: Option<NodeId>,
    window_bounds: Rect,
    unit: f64,
    runs: &mut text::Runs,
) -> Snapshot {
    let locale = painter.system_locale.as_str();
    let base = Context {
        parent: 0,
        locale,
        rtl: is_rtl(locale),
        hidden: false,
        password: false,
        disabled: false,
        in_modal: scene.modal.is_none(),
    };
    let mut root = Semantic::new(Role::Window);
    root.set_label(title);
    root.set_language(locale);
    root.set_bounds(window_bounds);
    let mut nodes = Vec::with_capacity(scene.nodes.len() + 1);
    nodes.push((ROOT, root));
    let mut ancestry = Vec::<Context<'_>>::with_capacity(scene.nodes.len());
    let mut focus = ROOT;
    let mut relations = Vec::new();
    for (index, view) in scene.nodes.iter().enumerate() {
        let mut context = view.parent.map_or(base, |i| ancestry[i]);
        let attrs = &view.attrs;
        context.hidden |=
            context.password || attrs.inert || omitted(view) || painter.is_overlay_hidden(view.id);
        context.password = is_password(view);
        context.disabled |= attrs.disabled;
        let entering_modal = scene.modal == Some(index);
        context.in_modal |= entering_modal;
        let has_locale = !attrs.locale.is_empty();
        if has_locale {
            context.locale = &attrs.locale;
        }
        context.rtl = match attrs.direction.as_str() {
            "ltr" => false,
            "rtl" => true,
            "auto" => is_rtl(context.locale),
            _ if has_locale => is_rtl(context.locale),
            _ => context.rtl,
        };
        if !context.hidden && context.in_modal && !scene.layers.outside_modal(index) {
            let id = SemanticId(view.id);
            let parent = if entering_modal { 0 } else { context.parent };
            let duplicate_label = view.kind == Kind::Text
                && !view.selectable()
                && attrs.role.is_empty()
                && attrs.a11y_live.is_none()
                && nodes[parent].1.label().is_some()
                && named_control(nodes[parent].1.role());
            if !duplicate_label {
                let scroll = painter.access_scroll(view.id);
                let role = role(view, scroll.is_some());
                let mut semantic = properties(view, role);
                semantic.set_language(context.locale);
                let direction = if context.rtl {
                    TextDirection::RightToLeft
                } else {
                    TextDirection::LeftToRight
                };
                semantic.set_text_direction(direction);
                if let Some(rect) = painter.bounds_for(view.id) {
                    semantic.set_bounds(Rect::new(
                        rect.x0 / unit,
                        rect.y0 / unit,
                        rect.x1 / unit,
                        rect.y1 / unit,
                    ));
                }
                if let Some((offset, end)) = scroll {
                    semantic.set_clips_children();
                    set_scroll(&mut semantic, offset / unit, end / unit, !context.disabled);
                }
                if context.disabled {
                    semantic.set_disabled();
                } else {
                    actions(&mut semantic, scene, painter, view, focused);
                    if focused == Some(view.id) {
                        focus = id;
                    }
                }
                nodes[parent].1.push_child(id);
                context.parent = nodes.len();
                if !context.password
                    && let Some(extra) = attrs.extra()
                    && (!extra.a11y_labelled_by.is_empty()
                        || !extra.a11y_described_by.is_empty()
                        || !extra.a11y_controls.is_empty()
                        || !extra.a11y_active_descendant.is_empty())
                {
                    relations.push((context.parent, extra));
                }
                nodes.push((id, semantic));
                if text_editor(view, role) {
                    runs.append(
                        &mut nodes,
                        context.parent,
                        &view.text,
                        painter.access_selection(view.id),
                        direction,
                    );
                }
            }
        }
        ancestry.push(context);
    }
    if !relations.is_empty() {
        resolve_relations(scene, &mut nodes, relations);
    }
    Snapshot { nodes, focus }
}

fn resolve_relations(
    scene: &Scene,
    nodes: &mut [(SemanticId, Semantic)],
    relations: Vec<(usize, &ExtraAttributes)>,
) {
    // Only emitted scene nodes can be targets. Keep duplicate names ambiguous
    // even when a third node claims the same name.
    let mut ids = HashMap::new();
    for (id, node) in nodes.iter() {
        if node.author_id().is_some()
            && let Some(view) = scene.node(id.0)
        {
            ids.entry(view.attrs.id.as_str())
                .and_modify(|target| *target = None)
                .or_insert((node.role() != Role::PasswordInput).then_some(*id));
        }
    }
    let mut seen = HashSet::new();
    for (index, attrs) in relations {
        let (source, node) = &mut nodes[index];
        let resolve = |name: &str| ids.get(name).copied().flatten().filter(|id| id != source);
        let mut link = |names: &str, push: fn(&mut Semantic, SemanticId)| {
            seen.clear();
            for target in names.split_ascii_whitespace().filter_map(resolve) {
                if seen.insert(target) {
                    push(node, target);
                }
            }
        };
        link(&attrs.a11y_labelled_by, Semantic::push_labelled_by);
        link(&attrs.a11y_described_by, Semantic::push_described_by);
        link(&attrs.a11y_controls, Semantic::push_controlled);
        if let Some(target) = resolve(&attrs.a11y_active_descendant)
            && ancestry(scene, target.0).skip(1).any(|ancestor| {
                ancestor.id == source.0 || node.controls().contains(&SemanticId(ancestor.id))
            })
        {
            node.set_active_descendant(target);
        }
    }
}

fn named_control(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::CheckBox
            | Role::RadioButton
            | Role::Switch
            | Role::ComboBox
            | Role::EditableComboBox
            | Role::Tab
            | Role::ListBoxOption
            | Role::MenuItem
    )
}

fn omitted(node: &Node) -> bool {
    node.attrs.a11y_hidden
        || node.attrs.a11y_private
        || (node.attrs.image.starts_with("icon:")
            && node.attrs.label.is_empty()
            && !can_activate(node))
}

fn editable(node: &Node) -> bool {
    node.kind == Kind::Input && node.input.is_some() && !is_password(node)
}

fn text_editor(view: &Node, role: Role) -> bool {
    (view.selectable() && !is_password(view))
        || (editable(view)
            && matches!(
                role,
                Role::TextInput
                    | Role::MultilineTextInput
                    | Role::SpinButton
                    | Role::EditableComboBox
            ))
}

pub(super) use glui_runtime_core::app::access::{ancestry, is_password, is_private};
pub(super) fn role(view: &Node, scrollable: bool) -> Role {
    let attrs = &view.attrs;
    // An input's secure mode takes precedence over a custom role.
    if is_password(view) {
        return Role::PasswordInput;
    }
    match attrs.role.as_str() {
        "alert" => Role::Alert,
        "alertdialog" => Role::AlertDialog,
        "article" => Role::Article,
        "banner" => Role::Banner,
        "blockquote" => Role::Blockquote,
        "button" | "toggle" => Role::Button,
        "canvas" => Role::Canvas,
        "cell" => Role::Cell,
        "checkbox" => Role::CheckBox,
        "code" => Role::Code,
        "columnheader" => Role::ColumnHeader,
        "combobox" if editable(view) => Role::EditableComboBox,
        "combobox" => Role::ComboBox,
        "dialog" => Role::Dialog,
        "document" => Role::Document,
        "form" => Role::Form,
        "grid" => Role::Grid,
        "gridcell" => Role::GridCell,
        "group" => Role::Group,
        "heading" => Role::Heading,
        "image" | "img" => Role::Image,
        "label" => Role::Label,
        "link" => Role::Link,
        "list" => Role::List,
        "listbox" => Role::ListBox,
        "listitem" => Role::ListItem,
        "main" => Role::Main,
        "menu" => Role::Menu,
        "menubar" => Role::MenuBar,
        "menuitem" => Role::MenuItem,
        "navigation" => Role::Navigation,
        "option" => Role::ListBoxOption,
        "paragraph" => Role::Paragraph,
        "progressbar" => Role::ProgressIndicator,
        "radio" => Role::RadioButton,
        "radiogroup" => Role::RadioGroup,
        "region" => Role::Region,
        "row" => Role::Row,
        "rowgroup" => Role::RowGroup,
        "rowheader" => Role::RowHeader,
        "search" => Role::Search,
        "separator" => Role::Splitter,
        "slider" => Role::Slider,
        "spinbutton" => Role::SpinButton,
        "status" => Role::Status,
        "switch" => Role::Switch,
        "tab" => Role::Tab,
        "table" => Role::Table,
        "tablist" => Role::TabList,
        "tabpanel" => Role::TabPanel,
        "textbox" if attrs.mode == "multiline" => Role::MultilineTextInput,
        "textbox" => Role::TextInput,
        "toolbar" => Role::Toolbar,
        "tooltip" => Role::Tooltip,
        "tree" => Role::Tree,
        "treegrid" => Role::TreeGrid,
        "treeitem" => Role::TreeItem,
        _ if attrs.modal || attrs.layer == Some(crate::app::events::LayerKind::Modal) => {
            Role::Dialog
        }
        _ => match view.kind {
            Kind::Text => Role::Label,
            Kind::Button => Role::Button,
            Kind::Input if attrs.mode == "multiline" => Role::MultilineTextInput,
            Kind::Input if attrs.mode == "number" => Role::SpinButton,
            Kind::Input => Role::TextInput,
            _ if !attrs.image.is_empty() => Role::Image,
            _ if can_activate(view) => Role::Button,
            _ if scrollable => Role::ScrollView,
            _ if !attrs.label.is_empty() => Role::Group,
            _ => Role::GenericContainer,
        },
    }
}

pub(super) fn live(mode: super::events::LiveMode) -> Live {
    use super::events::LiveMode;
    match mode {
        LiveMode::Off => Live::Off,
        LiveMode::Polite => Live::Polite,
        LiveMode::Assertive => Live::Assertive,
    }
}
pub(super) fn live_properties(view: &Node, role: Role) -> (Option<Live>, bool) {
    let implicit = match role {
        Role::Alert => Some(Live::Assertive),
        Role::Status => Some(Live::Polite),
        _ => None,
    };
    (
        view.attrs.a11y_live.map(live).or(implicit),
        view.attrs.a11y_atomic.unwrap_or(implicit.is_some()),
    )
}

fn properties(view: &Node, role: Role) -> Semantic {
    let mut node = Semantic::new(role);
    let attrs = &view.attrs;
    if !attrs.label.is_empty() {
        node.set_label(attrs.label.as_str());
    } else if view.kind != Kind::Input && role != Role::PasswordInput && !view.text.is_empty() {
        node.set_label(view.text.as_str());
    }
    if !attrs.description.is_empty() {
        node.set_description(attrs.description.as_str());
    }
    if !attrs.id.is_empty() {
        node.set_author_id(attrs.id.as_str());
    }
    if view.selectable() && role != Role::PasswordInput {
        node.set_read_only();
        node.set_value(view.text.as_str());
    }
    if view.kind == Kind::Input {
        if !view.placeholder.is_empty() {
            node.set_placeholder(view.placeholder.as_str());
        }
        // No value, length approximation, selected text or text run for passwords.
        if role != Role::PasswordInput {
            node.set_value(view.text.as_str());
        }
        if view.input.is_none() {
            node.set_read_only();
        }
    }
    if role != Role::PasswordInput {
        let value = attrs.a11y_value.or_else(|| {
            (role == Role::SpinButton)
                .then(|| view.text.parse::<f64>().ok())
                .flatten()
        });
        if let Some(value) = value.filter(|value| value.is_finite()) {
            node.set_numeric_value(value);
        }
        if let Some(min) = attrs.a11y_min.filter(|v| v.is_finite()) {
            node.set_min_numeric_value(min);
        }
        if let Some(max) = attrs.a11y_max.filter(|v| v.is_finite()) {
            node.set_max_numeric_value(max);
        }
        if matches!(role, Role::Slider | Role::SpinButton) {
            node.set_numeric_value_step(1.0);
        }
    }
    if let Some(sort) = attrs.a11y_sort {
        node.set_sort_direction(match sort {
            SortMode::Ascending => SortDirection::Ascending,
            SortMode::Descending => SortDirection::Descending,
            SortMode::Other => SortDirection::Other,
        });
    }
    if let Some(expanded) = attrs.a11y_expanded {
        node.set_expanded(expanded);
    }
    if let Some(level) = attrs.a11y_level.filter(|&level| level > 0) {
        node.set_level(level);
    }
    if attrs.invalid {
        node.set_invalid(Invalid::True);
    }
    if attrs.modal || attrs.layer == Some(crate::app::events::LayerKind::Modal) {
        node.set_modal();
    }
    if matches!(
        role,
        Role::Tab | Role::ListBoxOption | Role::TreeItem | Role::GridCell | Role::Row
    ) {
        node.set_selected(attrs.selected);
    }
    if matches!(role, Role::CheckBox | Role::RadioButton | Role::Switch) {
        node.set_toggled(if attrs.checked_mixed {
            Toggled::Mixed
        } else if attrs.checked {
            Toggled::True
        } else {
            Toggled::False
        });
    } else if role == Role::Button
        && let Some(state) = attrs.pressed
    {
        node.set_toggled(match state {
            CheckState::Unchecked => Toggled::False,
            CheckState::Checked => Toggled::True,
            CheckState::Mixed => Toggled::Mixed,
        });
    }
    match attrs.a11y_has_popup {
        None if matches!(role, Role::ComboBox | Role::EditableComboBox) => {
            node.set_has_popup(HasPopup::Listbox)
        }
        Some(Popup::Menu) => node.set_has_popup(HasPopup::Menu),
        Some(Popup::Listbox) => node.set_has_popup(HasPopup::Listbox),
        Some(Popup::Tree) => node.set_has_popup(HasPopup::Tree),
        Some(Popup::Grid) => node.set_has_popup(HasPopup::Grid),
        Some(Popup::Dialog) => node.set_has_popup(HasPopup::Dialog),
        Some(Popup::None) | None => {}
    }
    if let Some(orientation) = attrs.a11y_orientation {
        node.set_orientation(match orientation {
            Orientation::Horizontal => accesskit::Orientation::Horizontal,
            Orientation::Vertical => accesskit::Orientation::Vertical,
        });
    }
    if let Some(position) = attrs.a11y_pos_in_set {
        // AccessKit indexes from zero, unlike ARIA.
        node.set_position_in_set(position - 1);
    }
    if let Some(size) = attrs.a11y_set_size {
        node.set_size_of_set(size);
    }
    if role != Role::PasswordInput {
        let (live, atomic) = live_properties(view, role);
        if let Some(live) = live {
            node.set_live(live);
        }
        if atomic {
            node.set_live_atomic();
        }
    }
    node
}

fn actions(
    node: &mut Semantic,
    scene: &Scene,
    painter: &super::paint::Painter,
    view: &Node,
    focus: Option<NodeId>,
) {
    if can_focus(scene, painter, view.id) {
        node.add_action(Action::Focus);
        if focus == Some(view.id) {
            node.add_action(Action::Blur);
        }
    }
    if node.role() != Role::Slider && can_activate(view) && node.role() != Role::PasswordInput {
        node.add_action(Action::Click);
    }
    if node.role() != Role::PasswordInput
        && !view.selectable()
        && (editable(view) || handles(view, "set_value"))
    {
        node.add_action(Action::SetValue);
    }
    if text_editor(view, node.role()) {
        node.add_action(Action::SetTextSelection);
        if editable(view) {
            node.add_action(Action::ReplaceSelectedText);
        }
    }
    if matches!(node.role(), Role::Slider | Role::SpinButton) {
        for action in [Action::Increment, Action::Decrement] {
            if adjustment_key(view, action).is_some() {
                node.add_action(action);
            }
        }
    }
    if let Some(expanded) = view.attrs.a11y_expanded {
        let (event, action) = if expanded {
            ("collapse", Action::Collapse)
        } else {
            ("expand", Action::Expand)
        };
        let key = if expanded { "ArrowLeft" } else { "ArrowRight" };
        if handles(view, event) || node.role() == Role::TreeItem && handles_key(view, key) {
            node.add_action(action);
        }
    }
    node.add_action(Action::ScrollIntoView);
}

fn set_scroll(node: &mut Semantic, offset: Vec2, end: Vec2, enabled: bool) {
    for (offset, end, set, min, max, positive, negative) in [
        (
            offset.x,
            end.x,
            Semantic::set_scroll_x as fn(&mut Semantic, f64),
            Semantic::set_scroll_x_min as fn(&mut Semantic, f64),
            Semantic::set_scroll_x_max as fn(&mut Semantic, f64),
            Action::ScrollRight,
            Action::ScrollLeft,
        ),
        (
            offset.y,
            end.y,
            Semantic::set_scroll_y,
            Semantic::set_scroll_y_min,
            Semantic::set_scroll_y_max,
            Action::ScrollDown,
            Action::ScrollUp,
        ),
    ] {
        if end == 0.0 {
            continue;
        }
        set(node, offset);
        min(node, end.min(0.0));
        max(node, end.max(0.0));
        if enabled {
            if offset < end.max(0.0) {
                node.add_action(positive);
            }
            if offset > end.min(0.0) {
                node.add_action(negative);
            }
            node.add_action(Action::SetScrollOffset);
        }
    }
}

fn handles(node: &Node, event: &str) -> bool {
    node.attrs
        .handlers
        .iter()
        .any(|handler| handler.matches(event, None))
}

fn handles_key(node: &Node, key: &str) -> bool {
    node.attrs
        .handlers
        .iter()
        .any(|handler| handler.matches("key_down", Some(key)))
}

fn adjustment_key(node: &Node, action: Action) -> Option<&'static str> {
    let keys = if action == Action::Increment {
        ["ArrowUp", "ArrowRight"]
    } else {
        ["ArrowDown", "ArrowLeft"]
    };
    keys.into_iter().find(|key| handles_key(node, key))
}

/// Revalidate requests against current app state; queued actions must not
/// activate a removed control, escape a new modal, or reveal a private value.
pub(super) fn action_target(app: &App, id: NodeId, action: Action) -> Option<&Node> {
    let view = app.scene.node(id)?;
    if app.scene.blocked(id)
        || app.painter.is_overlay_hidden(id)
        || omitted(view)
        || ancestry(&app.scene, id)
            .skip(1)
            .any(|node| omitted(node) || is_password(node))
    {
        return None;
    }
    let scroll = app.painter.access_scroll(id);
    let mut supported = Semantic::new(role(view, scroll.is_some()));
    actions(&mut supported, &app.scene, &app.painter, view, app.focused);
    if let Some((offset, end)) = scroll {
        set_scroll(&mut supported, offset, end, true);
    }
    supported.supports_action(action).then_some(view)
}

pub(super) fn apply(
    app: &mut App,
    input: &mut Input,
    window: &dyn Window,
    PendingAction {
        request,
        selection,
        virtual_target,
    }: PendingAction,
) -> Result<bool> {
    if request.target_tree != TreeId::ROOT {
        return Ok(false);
    }
    if let Some((token, local)) = virtual_target {
        if !input.active || !window.has_focus() {
            return Ok(false);
        }
        return surfaces::perform(
            app,
            input,
            &super::window::adapter::Desktop(window),
            (token, local),
            request.action,
            request.data,
        );
    }
    let id = request.target_node.0;
    if id > u64::MAX / 2 {
        return Ok(false);
    }
    let Some(view) = action_target(app, id, request.action) else {
        return Ok(false);
    };
    match request.action {
        Action::Click => input::activate(app, id, "click", "")?,
        Action::Focus => {
            let accepted = input.access_focus(app, id, &super::window::adapter::Desktop(window))?;
            if accepted && !window.has_focus() {
                window.focus_window();
            }
            return Ok(accepted);
        }
        Action::Blur => {
            return input.access_blur(app, id, &super::window::adapter::Desktop(window));
        }
        Action::SetValue => {
            let value = match request.data {
                Some(ActionData::Value(value)) => value.into_string(),
                Some(ActionData::NumericValue(value)) if value.is_finite() => value.to_string(),
                _ => return Ok(false),
            };
            if handles(view, "set_value") {
                app.dispatch(id, "set_value", &value)?;
            } else {
                return input.access_set_value(app, id, &value);
            }
        }
        Action::SetTextSelection => {
            let Some((anchor, caret, expected)) = selection else {
                return Ok(false);
            };
            if view.text != expected {
                return Ok(false);
            }
            return input.access_selection(app, id, anchor, caret);
        }
        Action::ReplaceSelectedText => {
            if let Some(ActionData::Value(value)) = request.data {
                return input.access_replace(app, id, &value);
            }
            return Ok(false);
        }
        Action::Increment | Action::Decrement => {
            let key = adjustment_key(view, request.action).expect("validated adjustment action");
            app.dispatch(id, "key_down", key)?;
        }
        Action::Expand | Action::Collapse => {
            let (name, key) = if request.action == Action::Expand {
                ("expand", "ArrowRight")
            } else {
                ("collapse", "ArrowLeft")
            };
            if handles(view, name) {
                app.dispatch(id, name, "")?;
            } else {
                app.dispatch(id, "key_down", key)?;
            }
        }
        Action::ScrollIntoView => app.painter.reveal(id),
        Action::SetScrollOffset => {
            let (Some((offset, _)), Some(ActionData::SetScrollOffset(point))) =
                (app.painter.access_scroll(id), request.data)
            else {
                return Ok(false);
            };
            let unit = if cfg!(target_os = "macos") {
                window.scale_factor()
            } else {
                1.0
            };
            let delta = Vec2::new(point.x * unit - offset.x, point.y * unit - offset.y);
            return Ok(delta.x.is_finite()
                && delta.y.is_finite()
                && app.painter.access_scroll_by(id, delta));
        }
        Action::ScrollUp | Action::ScrollDown | Action::ScrollLeft | Action::ScrollRight => {
            let scale = window.scale_factor();
            let page = matches!(request.data, Some(ActionData::ScrollUnit(ScrollUnit::Page)));
            let horizontal = matches!(request.action, Action::ScrollLeft | Action::ScrollRight);
            let span = if page {
                app.painter.bounds_for(id).map_or(0.0, |rect| {
                    if horizontal {
                        rect.width()
                    } else {
                        rect.height()
                    }
                })
            } else {
                40.0 * scale
            };
            let delta = match request.action {
                Action::ScrollUp => Vec2::new(0.0, -span),
                Action::ScrollDown => Vec2::new(0.0, span),
                Action::ScrollLeft => Vec2::new(-span, 0.0),
                _ => Vec2::new(span, 0.0),
            };
            return Ok(app.painter.access_scroll_by(id, delta));
        }
        _ => return Ok(false),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Identity, Style, events::Attributes};

    #[test]
    fn text_roles_reach_semantic_nodes() -> Result<()> {
        let mut view = crate::app::paint::fixtures::node(1, Kind::Text, None, &[]);
        let mut budget = crate::app::budget::Budget::new(0, 0)?;
        for (name, expected) in [("blockquote", Role::Blockquote), ("code", Role::Code)] {
            view.attrs.set("role", name, &mut budget)?;
            assert_eq!(properties(&view, role(&view, false)).role(), expected);
        }
        Ok(())
    }

    #[test]
    fn header_sort_direction_can_change_and_clear() -> Result<()> {
        let mut view = crate::app::paint::fixtures::node(1, Kind::Text, None, &[]);
        let mut budget = crate::app::budget::Budget::new(0, 0)?;
        for (value, expected) in [
            ("ascending", Some(SortDirection::Ascending)),
            ("descending", Some(SortDirection::Descending)),
            ("other", Some(SortDirection::Other)),
            ("none", None),
        ] {
            view.attrs.set("a11y_sort", value, &mut budget)?;
            assert_eq!(
                properties(&view, Role::ColumnHeader).sort_direction(),
                expected
            );
        }
        Ok(())
    }

    #[test]
    fn live_attributes_override_role_defaults_independently() -> Result<()> {
        let mut view = crate::app::paint::fixtures::node(1, Kind::Text, None, &[]);
        let mut budget = crate::app::budget::Budget::new(0, 0)?;
        for (role, live) in [(Role::Alert, Live::Assertive), (Role::Status, Live::Polite)] {
            let node = properties(&view, role);
            assert_eq!(node.live(), Some(live));
            assert!(node.is_live_atomic());
        }
        assert_eq!(properties(&view, Role::Label).live(), None);
        view.attrs.set("a11y_live", "polite", &mut budget)?;
        let generic = properties(&view, Role::Label);
        assert_eq!(generic.live(), Some(Live::Polite));
        assert!(!generic.is_live_atomic());
        assert_eq!(properties(&view, Role::Alert).live(), Some(Live::Polite));
        view.attrs.set("a11y_atomic", "true", &mut budget)?;
        assert!(properties(&view, Role::Label).is_live_atomic());
        view.attrs.set("a11y_live", "assertive", &mut budget)?;
        view.attrs.set("a11y_atomic", "false", &mut budget)?;
        let status = properties(&view, Role::Status);
        assert_eq!(status.live(), Some(Live::Assertive));
        assert!(!status.is_live_atomic());
        view.attrs.set("a11y_live", "off", &mut budget)?;
        for role in [Role::Alert, Role::Status] {
            assert_eq!(properties(&view, role).live(), Some(Live::Off));
        }
        assert!(view.attrs.set("a11y_live", "urgent", &mut budget).is_err());
        assert!(view.attrs.set("a11y_atomic", "yes", &mut budget).is_err());
        Ok(())
    }

    fn live_snapshot(role: Role, live: Live, label: &str) -> Snapshot {
        let mut node = Semantic::new(role);
        node.set_live(live);
        node.set_label(label);
        Snapshot {
            nodes: vec![(SemanticId(1), node)],
            focus: ROOT,
        }
    }

    #[test]
    fn polite_updates_coalesce_until_deadline_and_transitions_are_immediate() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        let mut published = Published::default();
        let status = |label| live_snapshot(Role::Status, Live::Polite, label);
        assert_eq!(published.diff(status("0%"), true, now).nodes.len(), 1);
        assert!(published.diff(status("0%"), false, at(1)).nodes.is_empty());
        assert_eq!(published.pending_flush, None);
        for (ms, label) in [(16, "5%"), (32, "50%"), (249, "100%")] {
            assert!(
                published
                    .diff(status(label), false, at(ms))
                    .nodes
                    .is_empty()
            );
            assert_eq!(published.pending_flush, Some(at(250)));
            assert_eq!(published.nodes[&SemanticId(1)].label(), Some("0%"));
        }
        let flushed = published.diff(status("100%"), false, at(250));
        assert_eq!(flushed.nodes[0].1.label(), Some("100%"));
        assert_eq!(published.pending_flush, None);
        assert!(
            published
                .diff(status("100%"), false, at(251))
                .nodes
                .is_empty()
        );

        let changed = live_snapshot(Role::Alert, Live::Polite, "Retry");
        assert_eq!(published.diff(changed, false, at(252)).nodes.len(), 1);
        for label in ["Failed", "Disconnected", "Offline"] {
            let urgent = live_snapshot(Role::Alert, Live::Assertive, label);
            let update = published.diff(urgent, false, at(253));
            assert_eq!(update.nodes[0].1.label(), Some(label));
            assert_eq!(published.pending_flush, None);
        }
    }

    #[test]
    fn removing_a_pending_region_cancels_its_flush() {
        let now = Instant::now();
        let mut published = Published::default();
        let progress = |value| {
            let mut snapshot = live_snapshot(Role::ProgressIndicator, Live::Polite, "Upload");
            snapshot.nodes[0].1.set_numeric_value(value);
            snapshot
        };
        published.diff(progress(0.), true, now);
        assert!(published.diff(progress(50.), false, now).nodes.is_empty());
        assert!(published.pending_flush.is_some());
        published.diff(
            Snapshot {
                nodes: vec![],
                focus: ROOT,
            },
            false,
            now,
        );
        assert_eq!(published.pending_flush, None);
        assert!(published.polite_until.is_empty());
        assert_eq!(published.diff(progress(100.), false, now).nodes.len(), 1);
    }

    #[test]
    fn private_hidden_and_password_subtrees_cannot_publish_live_content() {
        use crate::app::paint::fixtures::node;
        let mut scene = Scene {
            nodes: vec![
                node(1, Kind::Column, None, &[]),
                node(2, Kind::Text, Some(0), &[]),
            ],
            ..Default::default()
        };
        scene.nodes[1].attrs.extra_mut().role = "alert".into();
        scene.nodes[1].text = "secret".into();
        scene.reindex();
        let mut published = Published::default();
        let now = Instant::now();
        for key in ["a11y_hidden", "a11y_private", "password"] {
            *scene.nodes[0].attrs.extra_mut() = crate::app::events::ExtraAttributes {
                a11y_hidden: key == "a11y_hidden",
                a11y_private: key == "a11y_private",
                mode: key.into(),
                a11y_live: Some(crate::app::events::LiveMode::Assertive),
                a11y_atomic: Some(true),
                ..Default::default()
            };
            let tree = build(
                &scene,
                &Default::default(),
                "Window",
                None,
                Rect::ZERO,
                1.,
                &mut text::Runs::default(),
            );
            let update = published.diff(tree, true, now);
            assert!(update.nodes.iter().all(|(id, node)| {
                id.0 != 2 && node.live().is_none() && !node.is_live_atomic()
            }));
        }
    }

    #[test]
    fn selectable_label_exposes_plain_runs_without_mutation_actions() {
        let view = Node {
            id: 1,
            keyed_container: false,
            identity: Identity::Root,
            parent: None,
            kind: Kind::Text,
            style: Style::from(glui_bytecode::Style::default()),
            text: "a界".into(),
            placeholder: String::new(),
            click: None,
            input: None,
            render: None,
            attrs: {
                let mut attrs = Attributes::default();
                attrs.selectable = true;
                attrs.extra_mut().spans = "v1;1,b;3,i".into();
                attrs
            },
        };
        let mut scene = Scene {
            nodes: vec![view],
            ..Default::default()
        };
        scene.reindex();
        let mut painter = super::super::paint::Painter::default();
        painter.set_selection(1, 1, 4);
        let tree = build(
            &scene,
            &painter,
            "Window",
            Some(1),
            Rect::new(0., 0., 100., 100.),
            1.,
            &mut text::Runs::default(),
        );
        let nodes: HashMap<_, _> = tree.nodes.into_iter().collect();
        let label = &nodes[&SemanticId(1)];
        assert_eq!(label.value(), Some("a界"));
        assert!(label.supports_action(Action::SetTextSelection));
        assert!(!label.supports_action(Action::ReplaceSelectedText));
        assert!(!label.supports_action(Action::SetValue));
        let selection = label.text_selection().unwrap();
        assert_eq!(
            (
                selection.anchor.character_index,
                selection.focus.character_index
            ),
            (1, 2)
        );
        assert_eq!(nodes[&selection.focus.node].value(), Some("a界"));
    }

    #[test]
    fn password_mode_never_exports_value_even_with_an_editable_role() {
        let view = Node {
            id: 1,
            keyed_container: false,
            identity: Identity::Root,
            parent: None,
            kind: Kind::Input,
            style: Style::from(glui_bytecode::Style::default()),
            text: "do-not-export".into(),
            placeholder: "Passphrase".into(),
            click: None,
            input: Some(glui_vm::Value::Bool(true)),
            render: None,
            attrs: {
                let mut attrs = Attributes::default();
                let extra = attrs.extra_mut();
                extra.mode = "password".into();
                extra.role = "spinbutton".into();
                extra.a11y_value = Some(123.0);
                attrs
            },
        };
        let role = role(&view, false);
        let mut node = properties(&view, role);
        let mut scene = Scene {
            nodes: vec![view],
            ..Scene::default()
        };
        scene.reindex();
        actions(
            &mut node,
            &scene,
            &Default::default(),
            &scene.nodes[0],
            Some(1),
        );
        assert_eq!(role, Role::PasswordInput);
        assert_eq!(node.value(), None);
        assert_eq!(node.numeric_value(), None);
        assert!(node.supports_action(Action::Focus));
        assert!(!node.supports_action(Action::SetValue));
        assert!(!node.supports_action(Action::SetTextSelection));
        assert!(!node.supports_action(Action::ReplaceSelectedText));
        assert!(is_private(&scene, 1));
    }

    #[test]
    fn active_modal_exposes_only_its_public_subtree() {
        let make = |id, parent, kind, text: &str, attrs| Node {
            keyed_container: false,
            id,
            identity: Identity::Position(id as usize),
            parent,
            kind,
            style: Style::from(glui_bytecode::Style::default()),
            text: text.into(),
            placeholder: String::new(),
            click: None,
            input: None,
            render: None,
            attrs,
        };
        let mut scene = Scene {
            nodes: vec![
                make(1, None, Kind::Column, "", Attributes::default()),
                make(
                    2,
                    Some(0),
                    Kind::Button,
                    "background",
                    Attributes::default(),
                ),
                make(3, Some(0), Kind::Column, "", Attributes::default()),
                make(4, Some(2), Kind::Column, "", Attributes::default()),
                make(
                    5,
                    Some(3),
                    Kind::Text,
                    "private descendant",
                    Attributes::default(),
                ),
                make(6, Some(2), Kind::Button, "accept", Attributes::default()),
            ],
            ..Scene::default()
        };
        scene.nodes[1].attrs.extra_mut().role = "alert".into();
        scene.nodes[2].attrs.modal = true;
        scene.nodes[2].attrs.extra_mut().locale = "ar".into();
        scene.nodes[3].attrs.extra_mut().a11y_private = true;
        scene.nodes[4].attrs.extra_mut().role = "status".into();
        scene.reindex();
        let snapshot = build(
            &scene,
            &super::super::paint::Painter::default(),
            "Window",
            Some(2),
            Rect::new(0.0, 0.0, 800.0, 500.0),
            1.0,
            &mut text::Runs::default(),
        );
        let nodes: HashMap<_, _> = snapshot.nodes.into_iter().collect();
        assert_eq!(
            snapshot.focus, ROOT,
            "background focus must not escape the modal"
        );
        assert_eq!(nodes[&ROOT].children(), &[SemanticId(3)]);
        assert_eq!(nodes[&SemanticId(3)].children(), &[SemanticId(6)]);
        assert_eq!(nodes[&SemanticId(6)].language(), Some("ar"));
        assert_eq!(
            nodes[&SemanticId(6)].text_direction(),
            Some(TextDirection::RightToLeft)
        );
        for id in [2, 4, 5] {
            assert!(!nodes.contains_key(&SemanticId(id)));
        }
    }
}
