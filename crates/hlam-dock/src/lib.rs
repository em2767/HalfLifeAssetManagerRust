//! Pure dock layout model for the StudioModel editor.
//!
//! Layout tree: nested splits, tab groups and panels. All operations are deterministic, hidden
//! panels are tracked separately and the whole state serializes to a compact RON document.

#![forbid(unsafe_code)]

use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PanelId {
    Cameras,
    Scene,
    ModelDisplay,
    Lighting,
    Sequences,
    BodyParts,
    Textures,
    ModelData,
    Bones,
    BoneControllers,
    PoseParameters,
    Attachments,
    Hitboxes,
    Transformation,
    Model,
    Ground,
    Background,
    FileBrowser,
    Messages,
}

impl PanelId {
    pub const ALL: [PanelId; 19] = [
        Self::Cameras,
        Self::Scene,
        Self::ModelDisplay,
        Self::Lighting,
        Self::Sequences,
        Self::BodyParts,
        Self::Textures,
        Self::ModelData,
        Self::Bones,
        Self::BoneControllers,
        Self::PoseParameters,
        Self::Attachments,
        Self::Hitboxes,
        Self::Transformation,
        Self::Model,
        Self::Ground,
        Self::Background,
        Self::FileBrowser,
        Self::Messages,
    ];

    pub const STUDIO_PANELS: [PanelId; 17] = [
        Self::Cameras,
        Self::Scene,
        Self::ModelDisplay,
        Self::Lighting,
        Self::Sequences,
        Self::BodyParts,
        Self::Textures,
        Self::ModelData,
        Self::Bones,
        Self::BoneControllers,
        Self::PoseParameters,
        Self::Attachments,
        Self::Hitboxes,
        Self::Transformation,
        Self::Model,
        Self::Ground,
        Self::Background,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Cameras => "Cameras",
            Self::Scene => "Scene",
            Self::ModelDisplay => "Model Display",
            Self::Lighting => "Lighting",
            Self::Sequences => "Sequences",
            Self::BodyParts => "Body Parts",
            Self::Textures => "Textures",
            Self::ModelData => "Model Data",
            Self::Bones => "Bones",
            Self::BoneControllers => "Bone Controllers",
            Self::PoseParameters => "Pose Parameters",
            Self::Attachments => "Attachments",
            Self::Hitboxes => "Hitboxes",
            Self::Transformation => "Transformation",
            Self::Model => "Model",
            Self::Ground => "Ground",
            Self::Background => "Background",
            Self::FileBrowser => "File Browser",
            Self::Messages => "Messages",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|panel| panel.name() == name)
    }

    fn to_ron_name(self) -> String {
        self.name().replace(' ', "_")
    }

    fn from_ron_name(name: &str) -> Option<Self> {
        Self::from_name(&name.replace('_', " "))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tabs {
    pub active: usize,
    pub panels: Vec<PanelId>,
}

impl Tabs {
    pub fn new(panels: Vec<PanelId>) -> Self {
        Self { active: 0, panels }
    }

    pub fn active_panel(&self) -> Option<PanelId> {
        self.panels.get(self.active).copied()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum LayoutNode {
    Panel(PanelId),
    Tabs(Tabs),
    Split {
        axis: Axis,
        ratio: f32,
        a: Box<LayoutNode>,
        b: Box<LayoutNode>,
    },
}

impl LayoutNode {
    pub fn leaves(&self, out: &mut Vec<PanelId>) {
        match self {
            Self::Panel(id) => out.push(*id),
            Self::Tabs(tabs) => out.extend(tabs.panels.iter().copied()),
            Self::Split { a, b, .. } => {
                a.leaves(out);
                b.leaves(out);
            }
        }
    }

    pub fn contains(&self, panel: PanelId) -> bool {
        match self {
            Self::Panel(id) => *id == panel,
            Self::Tabs(tabs) => tabs.panels.contains(&panel),
            Self::Split { a, b, .. } => a.contains(panel) || b.contains(panel),
        }
    }

    fn replace_leaf(
        &mut self,
        panel: PanelId,
        make: &mut impl FnMut(LayoutNode) -> LayoutNode,
    ) -> bool {
        match self {
            Self::Panel(id) if *id == panel => {
                let old = std::mem::replace(self, Self::Panel(panel));
                *self = make(old);
                true
            }
            Self::Tabs(tabs) if tabs.panels.contains(&panel) => {
                let old = std::mem::replace(self, Self::Panel(panel));
                *self = make(old);
                true
            }
            Self::Split { a, b, .. } => {
                if a.contains(panel) {
                    a.replace_leaf(panel, make)
                } else if b.contains(panel) {
                    b.replace_leaf(panel, make)
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Remove `panel` from the tree, collapsing single-child splits and empty tab groups.
    fn remove_panel(&mut self, panel: PanelId) -> bool {
        let old = std::mem::replace(self, LayoutNode::Tabs(Tabs::new(Vec::new())));
        let (new, removed) = remove_from(old, panel);
        *self = new;
        removed
    }

    fn append_to_tabs(&mut self, target: PanelId, panel: PanelId) -> bool {
        self.replace_leaf(target, &mut |old| match old {
            LayoutNode::Tabs(mut tabs) => {
                tabs.panels.push(panel);
                tabs.active = tabs.panels.len() - 1;
                LayoutNode::Tabs(tabs)
            }
            LayoutNode::Panel(id) => LayoutNode::Tabs(Tabs::new(vec![id, panel])),
            other => other,
        })
    }
}

fn remove_from(node: LayoutNode, panel: PanelId) -> (LayoutNode, bool) {
    match node {
        LayoutNode::Panel(id) if id == panel => (LayoutNode::Tabs(Tabs::new(Vec::new())), true),
        LayoutNode::Panel(id) => (LayoutNode::Panel(id), false),
        LayoutNode::Tabs(mut tabs) => {
            if let Some(index) = tabs.panels.iter().position(|p| *p == panel) {
                tabs.panels.remove(index);
                if tabs.active >= tabs.panels.len() && !tabs.panels.is_empty() {
                    tabs.active = tabs.panels.len() - 1;
                }
                (LayoutNode::Tabs(tabs), true)
            } else {
                (LayoutNode::Tabs(tabs), false)
            }
        }
        LayoutNode::Split { axis, ratio, a, b } => {
            let (na, ra) = remove_from(*a, panel);
            if ra && matches!(na, LayoutNode::Tabs(ref t) if t.panels.is_empty()) {
                return (*b, true);
            }
            let (nb, rb) = remove_from(*b, panel);
            if rb && matches!(nb, LayoutNode::Tabs(ref t) if t.panels.is_empty()) {
                return (na, true);
            }
            (
                LayoutNode::Split {
                    axis,
                    ratio,
                    a: Box::new(na),
                    b: Box::new(nb),
                },
                ra || rb,
            )
        }
    }
}

fn default_layout() -> LayoutNode {
    let left_panels: Vec<PanelId> = PanelId::STUDIO_PANELS
        .into_iter()
        .filter(|panel| *panel != PanelId::Cameras)
        .collect();
    LayoutNode::Split {
        axis: Axis::Horizontal,
        ratio: 0.68,
        a: Box::new(LayoutNode::Tabs(Tabs::new(left_panels))),
        b: Box::new(LayoutNode::Split {
            axis: Axis::Vertical,
            ratio: 0.62,
            a: Box::new(LayoutNode::Panel(PanelId::Cameras)),
            b: Box::new(LayoutNode::Tabs(Tabs::new(vec![
                PanelId::FileBrowser,
                PanelId::Messages,
            ]))),
        }),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockState {
    pub root: LayoutNode,
    pub hidden: Vec<PanelId>,
    pub focused: Option<PanelId>,
}

impl Default for DockState {
    fn default() -> Self {
        Self::reset()
    }
}

impl DockState {
    pub fn reset() -> Self {
        Self {
            root: default_layout(),
            hidden: Vec::new(),
            focused: Some(PanelId::ModelDisplay),
        }
    }

    /// Default layout matching the legacy Qt application: every StudioModel panel tabified in
    /// one bottom dock area (Model Display raised), with File Browser and Messages hidden until
    /// opened from the View menu.
    pub fn legacy() -> Self {
        let panels = PanelId::STUDIO_PANELS.to_vec();
        let active = panels
            .iter()
            .position(|panel| *panel == PanelId::ModelDisplay)
            .unwrap_or(0);
        Self {
            root: LayoutNode::Tabs(Tabs { active, panels }),
            hidden: vec![PanelId::FileBrowser, PanelId::Messages],
            focused: Some(PanelId::ModelDisplay),
        }
    }

    pub fn visible_panels(&self) -> Vec<PanelId> {
        let mut out = Vec::new();
        self.root.leaves(&mut out);
        out
    }

    pub fn is_visible(&self, panel: PanelId) -> bool {
        !self.hidden.contains(&panel) && self.root.contains(panel)
    }

    pub fn is_hidden(&self, panel: PanelId) -> bool {
        self.hidden.contains(&panel)
    }

    /// Split the leaf containing `panel` along `axis`, placing `new_panel` on the `b` side.
    pub fn split(&mut self, panel: PanelId, new_panel: PanelId, axis: Axis, ratio: f32) -> bool {
        if panel == new_panel || self.root.contains(new_panel) || !self.root.contains(panel) {
            return false;
        }
        let ratio = ratio.clamp(0.1, 0.9);
        let ok = self.root.replace_leaf(panel, &mut |old| LayoutNode::Split {
            axis,
            ratio,
            a: Box::new(old),
            b: Box::new(LayoutNode::Panel(new_panel)),
        });
        if ok {
            self.hidden.retain(|p| *p != new_panel);
            self.focused = Some(new_panel);
        }
        ok
    }

    /// Move an existing panel (removing it from wherever it is) into a new tab next to `target`.
    pub fn tab_into(&mut self, panel: PanelId, target: PanelId) -> bool {
        if panel == target || !self.root.contains(panel) || !self.root.contains(target) {
            return false;
        }
        if !self.root.remove_panel(panel) {
            return false;
        }
        let ok = self.root.append_to_tabs(target, panel);
        if ok {
            self.hidden.retain(|p| *p != panel);
            self.focused = Some(panel);
        }
        ok
    }

    /// Hide a panel, returning false if it was not visible.
    pub fn hide(&mut self, panel: PanelId) -> bool {
        let was_visible = self.root.contains(panel);
        if was_visible {
            self.root.remove_panel(panel);
        }
        if !self.hidden.contains(&panel) {
            self.hidden.push(panel);
            self.hidden.sort();
        }
        if self.focused == Some(panel) {
            self.focused = self.visible_panels().first().copied();
        }
        was_visible
    }

    /// Show a hidden panel as a tab in the last visible leaf (or as root if empty).
    pub fn show(&mut self, panel: PanelId) -> bool {
        self.hidden.retain(|p| *p != panel);
        if self.root.contains(panel) {
            return false;
        }
        let target = self.visible_panels().last().copied();
        if let Some(target) = target {
            self.root.append_to_tabs(target, panel);
        } else {
            self.root = LayoutNode::Panel(panel);
        }
        self.focused = Some(panel);
        true
    }

    pub fn toggle(&mut self, panel: PanelId) -> bool {
        if self.is_visible(panel) {
            self.hide(panel);
        } else {
            self.show(panel);
        }
        self.is_visible(panel)
    }

    pub fn focus(&mut self, panel: PanelId) -> bool {
        if !self.is_visible(panel) {
            return false;
        }
        fn walk(node: &mut LayoutNode, panel: PanelId) -> Option<bool> {
            match node {
                LayoutNode::Tabs(tabs) => {
                    let index = tabs.panels.iter().position(|p| *p == panel)?;
                    tabs.active = index;
                    Some(true)
                }
                LayoutNode::Split { a, b, .. } => walk(a, panel).or_else(|| walk(b, panel)),
                LayoutNode::Panel(id) => (*id == panel).then_some(false),
            }
        }
        if let Some(in_tabs) = walk(&mut self.root, panel) {
            if in_tabs {
                self.focused = Some(panel);
            }
            true
        } else {
            false
        }
    }

    pub fn active_panel_in_group(&self, panel: PanelId) -> Option<PanelId> {
        fn walk(node: &LayoutNode, panel: PanelId) -> Option<PanelId> {
            match node {
                LayoutNode::Tabs(tabs) => tabs
                    .panels
                    .contains(&panel)
                    .then(|| tabs.active_panel())
                    .flatten(),
                LayoutNode::Split { a, b, .. } => walk(a, panel).or_else(|| walk(b, panel)),
                LayoutNode::Panel(_) => None,
            }
        }
        walk(&self.root, panel)
    }

    pub fn to_ron(&self) -> String {
        let mut out = String::new();
        out.push_str("DockState(\n");
        let _ = writeln!(out, "    root: {},", node_to_ron(&self.root));
        let hidden = self
            .hidden
            .iter()
            .map(|p| p.to_ron_name())
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(out, "    hidden: [{hidden}],");
        let focused = self
            .focused
            .map(PanelId::to_ron_name)
            .unwrap_or_else(|| "None".to_string());
        let _ = writeln!(out, "    focused: {focused},");
        out.push_str(")\n");
        out
    }

    pub fn from_ron(text: &str) -> Option<Self> {
        let mut parser = RonParser::new(text);
        parser.expect_word("DockState")?;
        parser.expect_char('(')?;
        parser.expect_word("root")?;
        parser.expect_char(':')?;
        let root = parser.node()?;
        parser.expect_char(',')?;
        parser.expect_word("hidden")?;
        parser.expect_char(':')?;
        let mut hidden = Vec::new();
        parser.expect_char('[')?;
        loop {
            if parser.eat(']') {
                break;
            }
            let name = parser.word()?;
            hidden.push(PanelId::from_ron_name(&name)?);
            if parser.eat(',') {
                continue;
            }
            parser.expect_char(']')?;
            break;
        }
        parser.expect_char(',')?;
        parser.expect_word("focused")?;
        parser.expect_char(':')?;
        let focused = if parser.peek_word("None") {
            parser.word()?;
            None
        } else {
            let name = parser.word()?;
            Some(PanelId::from_ron_name(&name)?)
        };
        parser.skip_ws();
        let _ = parser.eat(',');
        parser.expect_char(')')?;
        hidden.sort();
        hidden.dedup();
        Some(Self {
            root,
            hidden,
            focused,
        })
    }
}

fn node_to_ron(node: &LayoutNode) -> String {
    match node {
        LayoutNode::Panel(id) => format!("Panel({})", id.to_ron_name()),
        LayoutNode::Tabs(tabs) => {
            let panels = tabs
                .panels
                .iter()
                .map(|p| p.to_ron_name())
                .collect::<Vec<_>>()
                .join(", ");
            format!("Tabs(active: {}, panels: [{panels}])", tabs.active)
        }
        LayoutNode::Split { axis, ratio, a, b } => {
            let axis = match axis {
                Axis::Horizontal => "Horizontal",
                Axis::Vertical => "Vertical",
            };
            format!(
                "Split(axis: {axis}, ratio: {ratio}, a: {}, b: {})",
                node_to_ron(a),
                node_to_ron(b)
            )
        }
    }
}

struct RonParser<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> RonParser<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, pos: 0 }
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.text[self.pos..].chars().next() {
            if ch.is_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn peek_word(&mut self, word: &str) -> bool {
        self.skip_ws();
        self.text[self.pos..].starts_with(word)
    }

    fn word(&mut self) -> Option<String> {
        self.skip_ws();
        let start = self.pos;
        for ch in self.text[self.pos..].chars() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        (self.pos > start).then(|| self.text[start..self.pos].to_string())
    }

    fn expect_word(&mut self, word: &str) -> Option<()> {
        self.skip_ws();
        let rest = &self.text[self.pos..];
        if !rest.starts_with(word) {
            return None;
        }
        let next = rest[word.len()..].chars().next();
        if next.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
            return None;
        }
        self.pos += word.len();
        Some(())
    }

    fn expect_char(&mut self, expected: char) -> Option<()> {
        self.skip_ws();
        if self.text[self.pos..].starts_with(expected) {
            self.pos += expected.len_utf8();
            Some(())
        } else {
            None
        }
    }

    fn eat(&mut self, expected: char) -> bool {
        self.skip_ws();
        if self.text[self.pos..].starts_with(expected) {
            self.pos += expected.len_utf8();
            true
        } else {
            false
        }
    }

    fn number(&mut self) -> Option<f32> {
        self.skip_ws();
        let start = self.pos;
        for ch in self.text[self.pos..].chars() {
            if ch.is_ascii_digit() || matches!(ch, '.' | '-' | '+') {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        self.text[start..self.pos].parse().ok()
    }

    fn panel_list(&mut self) -> Option<Vec<PanelId>> {
        self.expect_char('[')?;
        let mut panels = Vec::new();
        loop {
            if self.eat(']') {
                break;
            }
            let name = self.word()?;
            panels.push(PanelId::from_ron_name(&name)?);
            if self.eat(',') {
                continue;
            }
            self.expect_char(']')?;
            break;
        }
        Some(panels)
    }

    fn node(&mut self) -> Option<LayoutNode> {
        let tag = self.word()?;
        self.expect_char('(')?;
        match tag.as_str() {
            "Panel" => {
                let name = self.word()?;
                let id = PanelId::from_ron_name(&name)?;
                self.expect_char(')')?;
                Some(LayoutNode::Panel(id))
            }
            "Tabs" => {
                self.expect_word("active")?;
                self.expect_char(':')?;
                let active = self.number()? as usize;
                self.expect_char(',')?;
                self.expect_word("panels")?;
                self.expect_char(':')?;
                let panels = self.panel_list()?;
                self.expect_char(')')?;
                Some(LayoutNode::Tabs(Tabs { active, panels }))
            }
            "Split" => {
                self.expect_word("axis")?;
                self.expect_char(':')?;
                let axis_name = self.word()?;
                let axis = match axis_name.as_str() {
                    "Horizontal" => Axis::Horizontal,
                    "Vertical" => Axis::Vertical,
                    _ => return None,
                };
                self.expect_char(',')?;
                self.expect_word("ratio")?;
                self.expect_char(':')?;
                let ratio = self.number()?;
                self.expect_char(',')?;
                self.expect_word("a")?;
                self.expect_char(':')?;
                let a = self.node()?;
                self.expect_char(',')?;
                self.expect_word("b")?;
                self.expect_char(':')?;
                let b = self.node()?;
                self.expect_char(')')?;
                Some(LayoutNode::Split {
                    axis,
                    ratio,
                    a: Box::new(a),
                    b: Box::new(b),
                })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_contains_each_panel_once() {
        let dock = DockState::reset();
        let visible = dock.visible_panels();
        assert_eq!(visible.len(), PanelId::ALL.len());
        for panel in PanelId::ALL {
            assert_eq!(visible.iter().filter(|p| **p == panel).count(), 1);
            assert!(dock.is_visible(panel), "missing {:?}", panel);
        }
        assert_eq!(PanelId::STUDIO_PANELS.len(), 17);
        assert!(!dock.is_hidden(PanelId::Messages));
    }

    #[test]
    fn legacy_layout_tabifies_studio_panels_and_hides_utilities() {
        let dock = DockState::legacy();
        assert_eq!(dock.visible_panels(), PanelId::STUDIO_PANELS.to_vec());
        assert_eq!(dock.focused, Some(PanelId::ModelDisplay));
        assert_eq!(
            dock.active_panel_in_group(PanelId::ModelDisplay),
            Some(PanelId::ModelDisplay)
        );
        assert!(dock.is_hidden(PanelId::FileBrowser));
        assert!(dock.is_hidden(PanelId::Messages));
        assert!(!dock.is_visible(PanelId::FileBrowser));
        assert!(!dock.is_visible(PanelId::Messages));
        assert!(dock.root.contains(PanelId::Cameras));
    }

    #[test]
    fn split_tab_hide_show_focus_and_reset() {
        let mut dock = DockState::reset();
        assert!(dock.focus(PanelId::Scene));
        assert_eq!(dock.focused, Some(PanelId::Scene));
        assert_eq!(
            dock.active_panel_in_group(PanelId::Scene),
            Some(PanelId::Scene)
        );
        assert!(dock.focus(PanelId::FileBrowser));
        assert!(dock.hide(PanelId::Lighting));
        assert!(dock.split(PanelId::FileBrowser, PanelId::Lighting, Axis::Vertical, 0.5));
        assert!(!dock.is_hidden(PanelId::Lighting));
        assert!(dock.visible_panels().contains(&PanelId::Lighting));
        assert!(!dock.split(PanelId::FileBrowser, PanelId::Lighting, Axis::Vertical, 0.5));
        assert!(dock.tab_into(PanelId::Lighting, PanelId::Messages));
        assert!(dock.is_visible(PanelId::Lighting));
        assert_eq!(
            dock.active_panel_in_group(PanelId::Messages),
            Some(PanelId::Lighting)
        );
        assert!(dock.hide(PanelId::Lighting));
        assert!(dock.is_hidden(PanelId::Lighting));
        assert!(!dock.is_visible(PanelId::Lighting));
        assert!(!dock.hide(PanelId::Lighting));
        assert!(dock.show(PanelId::Lighting));
        assert!(dock.is_visible(PanelId::Lighting));
        assert!(!dock.show(PanelId::Lighting));
        assert!(!dock.toggle(PanelId::Messages));
        assert!(dock.is_hidden(PanelId::Messages));
        assert!(dock.toggle(PanelId::Messages));
        let previous = dock.clone();
        let restored = DockState::from_ron(&previous.to_ron()).expect("roundtrip");
        assert_eq!(restored, previous);
        assert_eq!(restored.visible_panels().len(), PanelId::ALL.len());
        dock.hide(PanelId::Cameras);
        dock.hide(PanelId::Scene);
        assert!(!dock.is_visible(PanelId::Cameras));
        let reset = DockState::reset();
        assert!(reset.is_visible(PanelId::Cameras));
        assert_eq!(reset.focused, Some(PanelId::ModelDisplay));
    }

    #[test]
    fn ron_serialization_is_stable_and_rejects_garbage() {
        let dock = DockState::reset();
        let text = dock.to_ron();
        let parsed = DockState::from_ron(&text).expect("parses");
        assert_eq!(parsed, dock);
        assert!(text.starts_with("DockState("));
        assert!(text.contains("Split("));
        assert!(text.contains("Tabs("));
        assert!(DockState::from_ron("nonsense").is_none());
        assert!(
            DockState::from_ron("DockState(root: Panel(NoSuchPanel), hidden: [], focused: None,)")
                .is_none()
        );
        let mut changed = dock.clone();
        assert!(changed.hide(PanelId::Hitboxes));
        assert!(changed.split(PanelId::Scene, PanelId::Hitboxes, Axis::Horizontal, 0.3));
        assert!(changed.is_visible(PanelId::Hitboxes));
        assert!(!changed.split(PanelId::Scene, PanelId::Hitboxes, Axis::Horizontal, 0.3));
        assert!(changed.hide(PanelId::Hitboxes));
        let reparsed = DockState::from_ron(&changed.to_ron()).expect("reparse");
        assert_eq!(reparsed, changed);
        assert!(reparsed.is_hidden(PanelId::Hitboxes));
    }
}
