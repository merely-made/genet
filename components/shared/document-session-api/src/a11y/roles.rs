use serde::{Deserialize, Serialize};

/// Each role with the name that scripts and reports use for it, and what AccessKit calls it.
macro_rules! roles {
    ($($(#[$about:meta])* $role:ident $({ $level:ident: $kind:ty })? $token:literal $native:ident,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum DocumentA11yRole {
            $($(#[$about])* $role $({ $level: $kind })?,)*
            /// An element that only holds others.
            Unknown,
        }

        impl DocumentA11yRole {
            #[cfg(any(test, feature = "accesskit"))]
            const ALL: &[Self] = &[$(Self::$role $({ $level: 0 })?,)*];

            fn from_token(token: &str) -> Option<Self> {
                match token {
                    $($token => Some(Self::$role $({ $level: 0 })?),)*
                    _ => None,
                }
            }

            /// The ARIA role, or a name of Genet's own for what ARIA has none for.
            pub fn token(self) -> Option<&'static str> {
                match self {
                    $(Self::$role $({ $level: _ })? => Some($token),)*
                    Self::Unknown => None,
                }
            }

            #[cfg(feature = "accesskit")]
            pub(super) fn native(self) -> accesskit::Role {
                match self {
                    $(Self::$role $({ $level: _ })? => accesskit::Role::$native,)*
                    Self::Unknown => accesskit::Role::GenericContainer,
                }
            }
        }
    };
}

roles! {
    Window "window" Window,
    Document "document" Document,
    Article "article" Article,
    Region "region" Region,
    Group "group" Group,
    Navigation "navigation" Navigation,
    Main "main" Main,
    /// Level 0 is one that nobody has given a level yet.
    Heading { level: u8 } "heading" Heading,
    Paragraph "paragraph" Paragraph,
    /// A run of the text of the node that holds it, which is read in ranges.
    StaticText "text" TextRun,
    Link "link" Link,
    Button "button" Button,
    TextField "textbox" TextInput,
    CheckBox "checkbox" CheckBox,
    RadioButton "radio" RadioButton,
    RadioGroup "radiogroup" RadioGroup,
    Switch "switch" Switch,
    ComboBox "combobox" ComboBox,
    List "list" List,
    ListItem "listitem" ListItem,
    ListBox "listbox" ListBox,
    ListBoxOption "option" ListBoxOption,
    Table "table" Table,
    Row "row" Row,
    Cell "cell" Cell,
    Grid "grid" Grid,
    TreeGrid "treegrid" TreeGrid,
    ColumnHeader "columnheader" ColumnHeader,
    RowHeader "rowheader" RowHeader,
    GridCell "gridcell" GridCell,
    Image "img" Image,
    Form "form" Form,
    Dialog "dialog" Dialog,
    Alert "alert" Alert,
    Menu "menu" Menu,
    MenuBar "menubar" MenuBar,
    MenuItem "menuitem" MenuItem,
    MenuItemCheckBox "menuitemcheckbox" MenuItemCheckBox,
    MenuItemRadio "menuitemradio" MenuItemRadio,
    TabList "tablist" TabList,
    Tab "tab" Tab,
    TabPanel "tabpanel" TabPanel,
    Tree "tree" Tree,
    TreeItem "treeitem" TreeItem,
    Slider "slider" Slider,
    SpinButton "spinbutton" SpinButton,
    Splitter "separator" Splitter,
    Toolbar "toolbar" Toolbar,
    ProgressIndicator "progressbar" ProgressIndicator,
    /// Words to read. The platforms leave out a plain container, and with it what it says.
    Label "label" Label,
    Status "status" Status,
    Log "log" Log,
    Note "note" Note,
    AlertDialog "alertdialog" AlertDialog,
    Application "application" Application,
    Banner "banner" Banner,
    Blockquote "blockquote" Blockquote,
    Caption "caption" Caption,
    Code "code" Code,
    Comment "comment" Comment,
    Complementary "complementary" Complementary,
    ContentInfo "contentinfo" ContentInfo,
    Definition "definition" Definition,
    Deletion "deletion" ContentDeletion,
    Emphasis "emphasis" Emphasis,
    Feed "feed" Feed,
    Figure "figure" Figure,
    Insertion "insertion" ContentInsertion,
    Mark "mark" Mark,
    Marquee "marquee" Marquee,
    Math "math" Math,
    Meter "meter" Meter,
    RowGroup "rowgroup" RowGroup,
    ScrollBar "scrollbar" ScrollBar,
    Search "search" Search,
    SearchBox "searchbox" SearchInput,
    SectionFooter "sectionfooter" SectionFooter,
    SectionHeader "sectionheader" SectionHeader,
    Strong "strong" Strong,
    Subscript "subscript" Label,
    Superscript "superscript" Label,
    Suggestion "suggestion" Suggestion,
    Term "term" Term,
    Time "time" Time,
    Timer "timer" Timer,
    Tooltip "tooltip" Tooltip,
}

impl DocumentA11yRole {
    /// What an ARIA role stands for. Of ARIA 1.2 `none`, `presentation` and `generic` stand for
    /// nothing here.
    pub fn from_aria(token: &str) -> Option<Self> {
        match token {
            "image" => Some(Self::Image),
            "directory" => Some(Self::List),
            _ => Self::from_token(token).filter(|role| role.aria_token().is_some()),
        }
    }

    pub fn aria_token(self) -> Option<&'static str> {
        match self {
            Self::Window | Self::StaticText | Self::Label => None,
            _ => self.token(),
        }
    }

    #[cfg(feature = "accesskit")]
    pub(super) fn from_native(native: accesskit::Role) -> Option<Self> {
        let mut roles = Self::ALL.iter().copied();
        roles.find(|role| role.native() == native)
    }
}

#[cfg(test)]
mod tests {
    use super::DocumentA11yRole::{self, *};

    #[test]
    fn a_role_is_found_by_its_aria_name() {
        for role in DocumentA11yRole::ALL {
            let token = role.token().expect("a name");
            let known = !matches!(role, Window | StaticText | Label);
            assert_eq!(DocumentA11yRole::from_aria(token), known.then_some(*role));
        }
        assert_eq!(DocumentA11yRole::from_aria("image"), Some(Image));
        assert_eq!(DocumentA11yRole::from_aria("directory"), Some(List));
        for none in ["none", "presentation", "generic", "", "Button"] {
            assert_eq!(DocumentA11yRole::from_aria(none), None);
        }
    }

    #[test]
    fn each_name_belongs_to_one_role() {
        let mut names: Vec<_> = DocumentA11yRole::ALL.iter().map(|r| r.token()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), DocumentA11yRole::ALL.len());
    }
}
