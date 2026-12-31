//! What an element is for someone who cannot see it.

use crate::geometry::Rect;
use crate::tree::NodeId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Group,
    Label,
    Button,
    CheckBox,
    /// One of several that exclude each other.
    RadioButton,
    /// One of a strip that chooses what is shown.
    Tab,
    List,
    ListItem,
    /// A virtual outline. The size of its set is the visible projection.
    Tree,
    /// An item in a flat preorder projection. Levels start at zero.
    TreeItem {
        level: usize,
        expanded: Option<bool>,
        selected: bool,
    },
    Canvas,
    Image,
    Menu,
    MenuItem,
    /// A value between two others, such as a capsule or the divider of two panes.
    Slider,
    /// A number that can be stepped, dragged or written.
    SpinButton,
    /// One line that can be written.
    TextField,
    /// Text of any length that can be written.
    TextArea,
    /// One line that can be written and is shown as dots.
    PasswordField,
    /// Nothing outside it can be used while it is open.
    Dialog,
}

/// An explicit request on a mounted outline row. Expansion is idempotent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeAction {
    Select,
    Expand,
    Collapse,
}

/// The role, name and state of an element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Semantics {
    pub role: Role,
    pub label: Option<String>,
    pub value: Option<String>,
    pub checked: Option<bool>,
    /// Position and count in a set, of which only a part may be in the tree.
    pub position: Option<(usize, usize)>,
    /// A text that can be read and copied, but not written.
    pub read_only: bool,
}

impl Semantics {
    pub fn new(role: Role) -> Self {
        Self {
            role,
            label: None,
            value: None,
            checked: None,
            position: None,
            read_only: false,
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// An element in the accessibility tree. The nodes come in reading order, parents first.
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticNode {
    pub id: NodeId,
    /// The closest ancestor that is in this tree too.
    pub parent: Option<NodeId>,
    pub bounds: Rect,
    pub focused: bool,
    pub focusable: bool,
    /// Whether it can be used, or a part it is in is disabled.
    pub enabled: bool,
    pub semantics: Semantics,
}
