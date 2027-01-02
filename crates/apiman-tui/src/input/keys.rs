//! The key table: one row for each key, context, and command (R10, FR-027). The input, the
//! help overlay, and the keyboard test all read this table.

use crossterm::event::{KeyCode, KeyModifiers};

use crate::app::{Focus, TokenButton};

/// A command of the user. Its keys are in `BINDINGS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Quit,
    NextPanel,
    PreviousPanel,
    CloseOverlay,
    OpenHelp,
    OpenLog,
    OpenPreferences,
    DialogPrevious,
    DialogNext,
    /// A move by some choices, or to an end of the list.
    DialogMove(isize),
    DialogConfirm,
    FormPrevious,
    FormNext,
    FormMove(isize),
    FormChange,
    FormSave,
    ToggleTree,
    TreeUp,
    TreeDown,
    TreePage(isize),
    TreeHome,
    TreeEnd,
    TreeActivate,
    TreeCollapse,
    TreeExpand,
    TreeNarrow,
    TreeWiden,
    TreeFind,
    TextBackspace,
    TextDelete,
    TextLeft,
    TextRight,
    TextHome,
    TextEnd,
    TextUp,
    TextDown,
    TextTab,
    TextConfirm,
    TabPrevious,
    TabNext,
    /// A move of the cursor by some rows, or to an end of the list.
    EditorMove(isize),
    EditorPage(isize),
    EditorPart(isize),
    EditorActivate,
    EditorChange,
    EditorAdd,
    EditorRemove,
    EditorClear,
    EditorDiscard,
    Save,
    Reload,
    OpenCollection,
    NewCollection,
    NewRequest,
    NewFolder,
    RenameItem,
    DeleteItem,
    Environment,
    Reveal,
    Send,
    Run,
    CancelRun,
    ResponseTab(isize),
    ResponseSide(isize),
    ResponseMove(isize),
    ResponsePage(isize),
    ResponseHome,
    ResponseEnd,
    ResponseList,
    ResponseOpen,
    ResponseMode,
    ResponseSearch,
    ResponseMatch(isize),
    HelpMove(isize),
    HelpPage(isize),
    Copy,
    CopyRows,
    ExternalEdit,
    GitToggle,
    GitRefresh,
    GitMove(isize),
    GitSide(isize),
    GitPage(isize),
    GitStage,
    GitEdit,
    GitCommit,
    GitPull,
    GitPush,
    FolderSettings,
    CollectionSettings,
    Token(TokenButton),
    SignInCopy,
    SignInConfirm,
    SignInCancel,
    SignInScroll(isize),
}

/// Where a key works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Context {
    /// Every context, including text fields.
    Global,
    /// Everywhere except inside a text field.
    Outside,
    /// The panel with the focus.
    Panel(Focus),
    /// An open dialog.
    Dialog,
    /// The preferences form.
    Form,
    /// A single-line or multiline text field.
    TextField,
    /// A text with more than one line. Its keys come before those of `TextField`.
    LongText,
    /// The prompt for a name, which also has the choice of the protocol. The letters go to the
    /// name, so this context has none.
    Name,
    /// The help overlay and the log viewer, which scroll their rows.
    Help,
    /// The sign-in dialog. It also has a text field, so its keys are not letters.
    SignIn,
}

/// One row of the key table.
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
    pub context: Context,
    pub command: Command,
    /// The translation key of the command in the help overlay.
    pub help_key: &'static str,
}

/// The key table. Each (key, context) pair appears at most once.
pub const BINDINGS: &[Binding] = &[
    Binding {
        code: KeyCode::Char('q'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Global,
        command: Command::Quit,
        help_key: "tui.action.quit",
    },
    Binding {
        code: KeyCode::Tab,
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::NextPanel,
        help_key: "tui.action.next_panel",
    },
    Binding {
        code: KeyCode::BackTab,
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::PreviousPanel,
        help_key: "tui.action.previous_panel",
    },
    Binding {
        code: KeyCode::Esc,
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::CloseOverlay,
        help_key: "tui.action.close_overlay",
    },
    Binding {
        code: KeyCode::F(1),
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::OpenHelp,
        help_key: "tui.action.help",
    },
    Binding {
        code: KeyCode::Char('y'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::Copy,
        help_key: "tui.action.copy",
    },
    Binding {
        code: KeyCode::Char('y'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::Copy,
        help_key: "tui.action.copy",
    },
    Binding {
        code: KeyCode::Char('Y'),
        modifiers: KeyModifiers::SHIFT,
        context: Context::Panel(Focus::Response),
        command: Command::CopyRows,
        help_key: "tui.action.copy_rows",
    },
    Binding {
        code: KeyCode::Char('e'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Global,
        command: Command::ExternalEdit,
        help_key: "tui.action.external_edit",
    },
    Binding {
        code: KeyCode::Char('g'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Global,
        command: Command::GitToggle,
        help_key: "tui.action.git_toggle",
    },
    Binding {
        code: KeyCode::Up,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Git),
        command: Command::GitMove(-1),
        help_key: "tui.action.git_move",
    },
    Binding {
        code: KeyCode::Down,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Git),
        command: Command::GitMove(1),
        help_key: "tui.action.git_move",
    },
    Binding {
        code: KeyCode::PageUp,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Git),
        command: Command::GitPage(-1),
        help_key: "tui.action.git_scroll",
    },
    Binding {
        code: KeyCode::PageDown,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Git),
        command: Command::GitPage(1),
        help_key: "tui.action.git_scroll",
    },
    Binding {
        code: KeyCode::Char('r'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Git),
        command: Command::GitRefresh,
        help_key: "tui.action.git_refresh",
    },
    Binding {
        code: KeyCode::Char(' '),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Git),
        command: Command::GitStage,
        help_key: "tui.action.git_stage",
    },
    Binding {
        code: KeyCode::Char('c'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Git),
        command: Command::GitEdit,
        help_key: "tui.action.git_edit",
    },
    Binding {
        code: KeyCode::F(10),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Git),
        command: Command::GitCommit,
        help_key: "tui.action.git_commit",
    },
    Binding {
        code: KeyCode::F(10),
        modifiers: KeyModifiers::NONE,
        context: Context::TextField,
        command: Command::GitCommit,
        help_key: "tui.action.git_commit",
    },
    Binding {
        code: KeyCode::Char('p'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Git),
        command: Command::GitPull,
        help_key: "tui.action.git_pull",
    },
    Binding {
        code: KeyCode::Char('P'),
        modifiers: KeyModifiers::SHIFT,
        context: Context::Panel(Focus::Git),
        command: Command::GitPush,
        help_key: "tui.action.git_push",
    },
    Binding {
        code: KeyCode::Char('?'),
        modifiers: KeyModifiers::SHIFT,
        context: Context::Outside,
        command: Command::OpenHelp,
        help_key: "tui.action.help",
    },
    Binding {
        code: KeyCode::Up,
        modifiers: KeyModifiers::NONE,
        context: Context::Help,
        command: Command::HelpMove(-1),
        help_key: "tui.action.help_scroll",
    },
    Binding {
        code: KeyCode::Down,
        modifiers: KeyModifiers::NONE,
        context: Context::Help,
        command: Command::HelpMove(1),
        help_key: "tui.action.help_scroll",
    },
    Binding {
        code: KeyCode::PageUp,
        modifiers: KeyModifiers::NONE,
        context: Context::Help,
        command: Command::HelpPage(-1),
        help_key: "tui.action.help_scroll",
    },
    Binding {
        code: KeyCode::PageDown,
        modifiers: KeyModifiers::NONE,
        context: Context::Help,
        command: Command::HelpPage(1),
        help_key: "tui.action.help_scroll",
    },
    Binding {
        code: KeyCode::F(8),
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::OpenLog,
        help_key: "tui.action.log",
    },
    Binding {
        code: KeyCode::F(9),
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::OpenPreferences,
        help_key: "tui.action.preferences",
    },
    Binding {
        code: KeyCode::Left,
        modifiers: KeyModifiers::NONE,
        context: Context::Dialog,
        command: Command::DialogPrevious,
        help_key: "tui.action.dialog_previous",
    },
    Binding {
        code: KeyCode::Right,
        modifiers: KeyModifiers::NONE,
        context: Context::Dialog,
        command: Command::DialogNext,
        help_key: "tui.action.dialog_next",
    },
    Binding {
        code: KeyCode::Enter,
        modifiers: KeyModifiers::NONE,
        context: Context::Dialog,
        command: Command::DialogConfirm,
        help_key: "tui.action.dialog_confirm",
    },
    Binding {
        code: KeyCode::Down,
        modifiers: KeyModifiers::NONE,
        context: Context::Dialog,
        command: Command::DialogNext,
        help_key: "tui.action.dialog_next",
    },
    Binding {
        code: KeyCode::Up,
        modifiers: KeyModifiers::NONE,
        context: Context::Dialog,
        command: Command::DialogPrevious,
        help_key: "tui.action.dialog_previous",
    },
    Binding {
        code: KeyCode::Up,
        modifiers: KeyModifiers::NONE,
        context: Context::Form,
        command: Command::FormPrevious,
        help_key: "tui.action.form_previous",
    },
    Binding {
        code: KeyCode::Down,
        modifiers: KeyModifiers::NONE,
        context: Context::Form,
        command: Command::FormNext,
        help_key: "tui.action.form_next",
    },
    Binding {
        code: KeyCode::Enter,
        modifiers: KeyModifiers::NONE,
        context: Context::Form,
        command: Command::FormChange,
        help_key: "tui.action.form_change",
    },
    Binding {
        code: KeyCode::Char(' '),
        modifiers: KeyModifiers::NONE,
        context: Context::Form,
        command: Command::FormChange,
        help_key: "tui.action.form_change",
    },
    Binding {
        code: KeyCode::Char('s'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Form,
        command: Command::FormSave,
        help_key: "tui.action.form_save",
    },
    Binding {
        code: KeyCode::Char('t'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Global,
        command: Command::ToggleTree,
        help_key: "tui.action.toggle_tree",
    },
    Binding {
        code: KeyCode::Up,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::TreeUp,
        help_key: "tui.action.tree_up",
    },
    Binding {
        code: KeyCode::Down,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::TreeDown,
        help_key: "tui.action.tree_down",
    },
    Binding {
        code: KeyCode::Home,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::TreeHome,
        help_key: "tui.action.tree_home",
    },
    Binding {
        code: KeyCode::End,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::TreeEnd,
        help_key: "tui.action.tree_end",
    },
    Binding {
        code: KeyCode::Enter,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::TreeActivate,
        help_key: "tui.action.tree_activate",
    },
    Binding {
        code: KeyCode::Left,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::TreeCollapse,
        help_key: "tui.action.tree_collapse",
    },
    Binding {
        code: KeyCode::Right,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::TreeExpand,
        help_key: "tui.action.tree_expand",
    },
    Binding {
        code: KeyCode::Char('<'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::TreeNarrow,
        help_key: "tui.action.tree_narrow",
    },
    Binding {
        code: KeyCode::Char('>'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::TreeWiden,
        help_key: "tui.action.tree_widen",
    },
    Binding {
        code: KeyCode::Char('/'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::TreeFind,
        help_key: "tui.action.tree_find",
    },
    Binding {
        code: KeyCode::Backspace,
        modifiers: KeyModifiers::NONE,
        context: Context::TextField,
        command: Command::TextBackspace,
        help_key: "tui.action.text_backspace",
    },
    Binding {
        code: KeyCode::Delete,
        modifiers: KeyModifiers::NONE,
        context: Context::TextField,
        command: Command::TextDelete,
        help_key: "tui.action.text_delete",
    },
    Binding {
        code: KeyCode::Left,
        modifiers: KeyModifiers::NONE,
        context: Context::TextField,
        command: Command::TextLeft,
        help_key: "tui.action.text_left",
    },
    Binding {
        code: KeyCode::Right,
        modifiers: KeyModifiers::NONE,
        context: Context::TextField,
        command: Command::TextRight,
        help_key: "tui.action.text_right",
    },
    Binding {
        code: KeyCode::Home,
        modifiers: KeyModifiers::NONE,
        context: Context::TextField,
        command: Command::TextHome,
        help_key: "tui.action.text_home",
    },
    Binding {
        code: KeyCode::End,
        modifiers: KeyModifiers::NONE,
        context: Context::TextField,
        command: Command::TextEnd,
        help_key: "tui.action.text_end",
    },
    Binding {
        code: KeyCode::Enter,
        modifiers: KeyModifiers::NONE,
        context: Context::TextField,
        command: Command::TextConfirm,
        help_key: "tui.action.text_confirm",
    },
    Binding {
        code: KeyCode::Char('['),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::TabPrevious,
        help_key: "tui.action.tab_previous",
    },
    Binding {
        code: KeyCode::Char(']'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::TabNext,
        help_key: "tui.action.tab_next",
    },
    Binding {
        code: KeyCode::Up,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::EditorMove(-1),
        help_key: "tui.action.editor_up",
    },
    Binding {
        code: KeyCode::Down,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::EditorMove(1),
        help_key: "tui.action.editor_down",
    },
    Binding {
        code: KeyCode::Enter,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::EditorActivate,
        help_key: "tui.action.editor_activate",
    },
    Binding {
        code: KeyCode::Char(' '),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::EditorChange,
        help_key: "tui.action.editor_change",
    },
    Binding {
        code: KeyCode::Char('a'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::EditorAdd,
        help_key: "tui.action.editor_add",
    },
    Binding {
        code: KeyCode::Char('d'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::EditorRemove,
        help_key: "tui.action.editor_remove",
    },
    Binding {
        code: KeyCode::Backspace,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::EditorClear,
        help_key: "tui.action.editor_clear",
    },
    Binding {
        code: KeyCode::Char('u'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Editor),
        command: Command::EditorDiscard,
        help_key: "tui.action.editor_discard",
    },
    Binding {
        code: KeyCode::Char('s'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Global,
        command: Command::Save,
        help_key: "tui.action.save",
    },
    Binding {
        code: KeyCode::Char('r'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Global,
        command: Command::Reload,
        help_key: "tui.action.reload",
    },
    Binding {
        code: KeyCode::Char('o'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Global,
        command: Command::OpenCollection,
        help_key: "tui.action.open_collection",
    },
    Binding {
        code: KeyCode::Char('n'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Global,
        command: Command::NewCollection,
        help_key: "tui.action.new_collection",
    },
    Binding {
        code: KeyCode::Char('a'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::NewRequest,
        help_key: "tui.action.new_request",
    },
    Binding {
        code: KeyCode::Char('A'),
        modifiers: KeyModifiers::SHIFT,
        context: Context::Panel(Focus::Tree),
        command: Command::NewFolder,
        help_key: "tui.action.new_folder",
    },
    Binding {
        code: KeyCode::F(2),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::RenameItem,
        help_key: "tui.action.rename",
    },
    Binding {
        code: KeyCode::Char('d'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Tree),
        command: Command::DeleteItem,
        help_key: "tui.action.delete",
    },
    Binding {
        code: KeyCode::F(4),
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::Environment,
        help_key: "tui.action.environment",
    },
    Binding {
        code: KeyCode::F(7),
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::Reveal,
        help_key: "tui.action.reveal",
    },
    Binding {
        code: KeyCode::F(5),
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::Send,
        help_key: "tui.action.send",
    },
    Binding {
        code: KeyCode::F(6),
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::Run,
        help_key: "tui.action.run",
    },
    Binding {
        code: KeyCode::Char('c'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Global,
        command: Command::CancelRun,
        help_key: "tui.action.cancel_run",
    },
    Binding {
        code: KeyCode::Left,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponseSide(-1),
        help_key: "tui.action.response_side",
    },
    Binding {
        code: KeyCode::Right,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponseSide(1),
        help_key: "tui.action.response_side",
    },
    Binding {
        code: KeyCode::Up,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponseMove(-1),
        help_key: "tui.action.response_move",
    },
    Binding {
        code: KeyCode::Down,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponseMove(1),
        help_key: "tui.action.response_move",
    },
    Binding {
        code: KeyCode::PageUp,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponsePage(-1),
        help_key: "tui.action.response_page",
    },
    Binding {
        code: KeyCode::PageDown,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponsePage(1),
        help_key: "tui.action.response_page",
    },
    Binding {
        code: KeyCode::Char('r'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponseList,
        help_key: "tui.action.response_list",
    },
    Binding {
        code: KeyCode::Enter,
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponseOpen,
        help_key: "tui.action.response_open",
    },
    Binding {
        code: KeyCode::Char('v'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponseMode,
        help_key: "tui.action.response_mode",
    },
    Binding {
        code: KeyCode::Char('/'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponseSearch,
        help_key: "tui.action.response_search",
    },
    Binding {
        code: KeyCode::Char('n'),
        modifiers: KeyModifiers::NONE,
        context: Context::Panel(Focus::Response),
        command: Command::ResponseMatch(1),
        help_key: "tui.action.response_match",
    },
    Binding {
        code: KeyCode::Char('N'),
        modifiers: KeyModifiers::SHIFT,
        context: Context::Panel(Focus::Response),
        command: Command::ResponseMatch(-1),
        help_key: "tui.action.response_match",
    },
    key(
        KeyCode::Char('e'),
        KeyModifiers::NONE,
        TREE,
        Command::FolderSettings,
        "tui.action.folder_settings",
    ),
    key(
        KeyCode::Char('E'),
        KeyModifiers::SHIFT,
        TREE,
        Command::CollectionSettings,
        "tui.action.collection_settings",
    ),
    key(
        KeyCode::Char('t'),
        KeyModifiers::NONE,
        EDITOR,
        Command::Token(TokenButton::Get),
        "tui.action.token_get",
    ),
    key(
        KeyCode::Char('r'),
        KeyModifiers::NONE,
        EDITOR,
        Command::Token(TokenButton::Refresh),
        "tui.action.token_refresh",
    ),
    key(
        KeyCode::Char('x'),
        KeyModifiers::NONE,
        EDITOR,
        Command::Token(TokenButton::Clear),
        "tui.action.token_clear",
    ),
    key(
        KeyCode::F(3),
        KeyModifiers::NONE,
        Context::SignIn,
        Command::SignInCopy,
        "tui.action.sign_in_copy",
    ),
    key(
        KeyCode::Enter,
        KeyModifiers::NONE,
        Context::SignIn,
        Command::SignInConfirm,
        "tui.action.sign_in_confirm",
    ),
    key(
        KeyCode::Esc,
        KeyModifiers::NONE,
        Context::SignIn,
        Command::SignInCancel,
        "tui.action.sign_in_cancel",
    ),
    key(
        KeyCode::Up,
        KeyModifiers::NONE,
        Context::SignIn,
        Command::SignInScroll(-1),
        "tui.action.sign_in_scroll",
    ),
    key(
        KeyCode::Down,
        KeyModifiers::NONE,
        Context::SignIn,
        Command::SignInScroll(1),
        "tui.action.sign_in_scroll",
    ),
    // The other keys of a command come after its first one, which the key hints show.
    key(
        KeyCode::Char('k'),
        KeyModifiers::NONE,
        TREE,
        Command::TreeUp,
        "tui.action.tree_up",
    ),
    key(
        KeyCode::Char('j'),
        KeyModifiers::NONE,
        TREE,
        Command::TreeDown,
        "tui.action.tree_down",
    ),
    key(
        KeyCode::Char('h'),
        KeyModifiers::NONE,
        TREE,
        Command::TreeCollapse,
        "tui.action.tree_collapse",
    ),
    key(
        KeyCode::Char('l'),
        KeyModifiers::NONE,
        TREE,
        Command::TreeExpand,
        "tui.action.tree_expand",
    ),
    key(
        KeyCode::Char('g'),
        KeyModifiers::NONE,
        TREE,
        Command::TreeHome,
        "tui.action.tree_home",
    ),
    key(
        KeyCode::Char('G'),
        KeyModifiers::NONE,
        TREE,
        Command::TreeEnd,
        "tui.action.tree_end",
    ),
    key(
        KeyCode::PageUp,
        KeyModifiers::NONE,
        TREE,
        Command::TreePage(-1),
        "tui.action.page_up",
    ),
    key(
        KeyCode::PageDown,
        KeyModifiers::NONE,
        TREE,
        Command::TreePage(1),
        "tui.action.page_down",
    ),
    key(
        KeyCode::Left,
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorPart(-1),
        "tui.action.editor_part",
    ),
    key(
        KeyCode::Right,
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorPart(1),
        "tui.action.editor_part",
    ),
    key(
        KeyCode::Char('k'),
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorMove(-1),
        "tui.action.editor_up",
    ),
    key(
        KeyCode::Char('j'),
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorMove(1),
        "tui.action.editor_down",
    ),
    key(
        KeyCode::Char('h'),
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorPart(-1),
        "tui.action.editor_part",
    ),
    key(
        KeyCode::Char('l'),
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorPart(1),
        "tui.action.editor_part",
    ),
    key(
        KeyCode::PageUp,
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorPage(-1),
        "tui.action.page_up",
    ),
    key(
        KeyCode::PageDown,
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorPage(1),
        "tui.action.page_down",
    ),
    key(
        KeyCode::Home,
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorMove(isize::MIN),
        "tui.action.first_row",
    ),
    key(
        KeyCode::Char('g'),
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorMove(isize::MIN),
        "tui.action.first_row",
    ),
    key(
        KeyCode::End,
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorMove(isize::MAX),
        "tui.action.last_row",
    ),
    key(
        KeyCode::Char('G'),
        KeyModifiers::NONE,
        EDITOR,
        Command::EditorMove(isize::MAX),
        "tui.action.last_row",
    ),
    key(
        KeyCode::Char('['),
        KeyModifiers::NONE,
        RESPONSE,
        Command::ResponseTab(-1),
        "tui.action.response_tab",
    ),
    key(
        KeyCode::Char(']'),
        KeyModifiers::NONE,
        RESPONSE,
        Command::ResponseTab(1),
        "tui.action.response_tab",
    ),
    key(
        KeyCode::Char('h'),
        KeyModifiers::NONE,
        RESPONSE,
        Command::ResponseSide(-1),
        "tui.action.response_side",
    ),
    key(
        KeyCode::Char('l'),
        KeyModifiers::NONE,
        RESPONSE,
        Command::ResponseSide(1),
        "tui.action.response_side",
    ),
    key(
        KeyCode::Char('k'),
        KeyModifiers::NONE,
        RESPONSE,
        Command::ResponseMove(-1),
        "tui.action.response_move",
    ),
    key(
        KeyCode::Char('j'),
        KeyModifiers::NONE,
        RESPONSE,
        Command::ResponseMove(1),
        "tui.action.response_move",
    ),
    key(
        KeyCode::Home,
        KeyModifiers::NONE,
        RESPONSE,
        Command::ResponseHome,
        "tui.action.first_row",
    ),
    key(
        KeyCode::Char('g'),
        KeyModifiers::NONE,
        RESPONSE,
        Command::ResponseHome,
        "tui.action.first_row",
    ),
    key(
        KeyCode::End,
        KeyModifiers::NONE,
        RESPONSE,
        Command::ResponseEnd,
        "tui.action.last_row",
    ),
    key(
        KeyCode::Char('G'),
        KeyModifiers::NONE,
        RESPONSE,
        Command::ResponseEnd,
        "tui.action.last_row",
    ),
    key(
        KeyCode::Left,
        KeyModifiers::NONE,
        GIT,
        Command::GitSide(-1),
        "tui.action.git_side",
    ),
    key(
        KeyCode::Right,
        KeyModifiers::NONE,
        GIT,
        Command::GitSide(1),
        "tui.action.git_side",
    ),
    key(
        KeyCode::Char('h'),
        KeyModifiers::NONE,
        GIT,
        Command::GitSide(-1),
        "tui.action.git_side",
    ),
    key(
        KeyCode::Char('l'),
        KeyModifiers::NONE,
        GIT,
        Command::GitSide(1),
        "tui.action.git_side",
    ),
    key(
        KeyCode::Char('k'),
        KeyModifiers::NONE,
        GIT,
        Command::GitMove(-1),
        "tui.action.git_move",
    ),
    key(
        KeyCode::Char('j'),
        KeyModifiers::NONE,
        GIT,
        Command::GitMove(1),
        "tui.action.git_move",
    ),
    key(
        KeyCode::Home,
        KeyModifiers::NONE,
        GIT,
        Command::GitMove(isize::MIN),
        "tui.action.first_row",
    ),
    key(
        KeyCode::Char('g'),
        KeyModifiers::NONE,
        GIT,
        Command::GitMove(isize::MIN),
        "tui.action.first_row",
    ),
    key(
        KeyCode::End,
        KeyModifiers::NONE,
        GIT,
        Command::GitMove(isize::MAX),
        "tui.action.last_row",
    ),
    key(
        KeyCode::Char('G'),
        KeyModifiers::NONE,
        GIT,
        Command::GitMove(isize::MAX),
        "tui.action.last_row",
    ),
    key(
        KeyCode::BackTab,
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogPrevious,
        "tui.action.dialog_previous",
    ),
    key(
        KeyCode::Tab,
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogNext,
        "tui.action.dialog_next",
    ),
    key(
        KeyCode::Char('h'),
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogPrevious,
        "tui.action.dialog_previous",
    ),
    key(
        KeyCode::Char('l'),
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogNext,
        "tui.action.dialog_next",
    ),
    key(
        KeyCode::Char('k'),
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogPrevious,
        "tui.action.dialog_previous",
    ),
    key(
        KeyCode::Char('j'),
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogNext,
        "tui.action.dialog_next",
    ),
    key(
        KeyCode::PageUp,
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogMove(-10),
        "tui.action.page_up",
    ),
    key(
        KeyCode::PageDown,
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogMove(10),
        "tui.action.page_down",
    ),
    key(
        KeyCode::Home,
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogMove(isize::MIN),
        "tui.action.first_row",
    ),
    key(
        KeyCode::Char('g'),
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogMove(isize::MIN),
        "tui.action.first_row",
    ),
    key(
        KeyCode::End,
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogMove(isize::MAX),
        "tui.action.last_row",
    ),
    key(
        KeyCode::Char('G'),
        KeyModifiers::NONE,
        Context::Dialog,
        Command::DialogMove(isize::MAX),
        "tui.action.last_row",
    ),
    key(
        KeyCode::BackTab,
        KeyModifiers::NONE,
        Context::Form,
        Command::FormPrevious,
        "tui.action.form_previous",
    ),
    key(
        KeyCode::Tab,
        KeyModifiers::NONE,
        Context::Form,
        Command::FormNext,
        "tui.action.form_next",
    ),
    key(
        KeyCode::Char('k'),
        KeyModifiers::NONE,
        Context::Form,
        Command::FormPrevious,
        "tui.action.form_previous",
    ),
    key(
        KeyCode::Char('j'),
        KeyModifiers::NONE,
        Context::Form,
        Command::FormNext,
        "tui.action.form_next",
    ),
    key(
        KeyCode::Home,
        KeyModifiers::NONE,
        Context::Form,
        Command::FormMove(isize::MIN),
        "tui.action.first_row",
    ),
    key(
        KeyCode::Char('g'),
        KeyModifiers::NONE,
        Context::Form,
        Command::FormMove(isize::MIN),
        "tui.action.first_row",
    ),
    key(
        KeyCode::End,
        KeyModifiers::NONE,
        Context::Form,
        Command::FormMove(isize::MAX),
        "tui.action.last_row",
    ),
    key(
        KeyCode::Char('G'),
        KeyModifiers::NONE,
        Context::Form,
        Command::FormMove(isize::MAX),
        "tui.action.last_row",
    ),
    key(
        KeyCode::Char('k'),
        KeyModifiers::NONE,
        Context::Help,
        Command::HelpMove(-1),
        "tui.action.help_scroll",
    ),
    key(
        KeyCode::Char('j'),
        KeyModifiers::NONE,
        Context::Help,
        Command::HelpMove(1),
        "tui.action.help_scroll",
    ),
    key(
        KeyCode::Home,
        KeyModifiers::NONE,
        Context::Help,
        Command::HelpMove(isize::MIN),
        "tui.action.first_row",
    ),
    key(
        KeyCode::Char('g'),
        KeyModifiers::NONE,
        Context::Help,
        Command::HelpMove(isize::MIN),
        "tui.action.first_row",
    ),
    key(
        KeyCode::End,
        KeyModifiers::NONE,
        Context::Help,
        Command::HelpMove(isize::MAX),
        "tui.action.last_row",
    ),
    key(
        KeyCode::Char('G'),
        KeyModifiers::NONE,
        Context::Help,
        Command::HelpMove(isize::MAX),
        "tui.action.last_row",
    ),
    key(
        KeyCode::Up,
        KeyModifiers::NONE,
        Context::Name,
        Command::DialogPrevious,
        "tui.action.dialog_previous",
    ),
    key(
        KeyCode::Down,
        KeyModifiers::NONE,
        Context::Name,
        Command::DialogNext,
        "tui.action.dialog_next",
    ),
    key(
        KeyCode::BackTab,
        KeyModifiers::NONE,
        Context::Name,
        Command::DialogPrevious,
        "tui.action.dialog_previous",
    ),
    key(
        KeyCode::Tab,
        KeyModifiers::NONE,
        Context::Name,
        Command::DialogNext,
        "tui.action.dialog_next",
    ),
    key(
        KeyCode::Up,
        KeyModifiers::NONE,
        Context::LongText,
        Command::TextUp,
        "tui.action.text_up",
    ),
    key(
        KeyCode::Down,
        KeyModifiers::NONE,
        Context::LongText,
        Command::TextDown,
        "tui.action.text_down",
    ),
    key(
        KeyCode::Tab,
        KeyModifiers::NONE,
        Context::LongText,
        Command::TextTab,
        "tui.action.text_tab",
    ),
    key(
        KeyCode::Enter,
        KeyModifiers::CONTROL,
        Context::Global,
        Command::Send,
        "tui.action.send",
    ),
];

const TREE: Context = Context::Panel(Focus::Tree);
const EDITOR: Context = Context::Panel(Focus::Editor);
const RESPONSE: Context = Context::Panel(Focus::Response);
const GIT: Context = Context::Panel(Focus::Git);

/// One row of the table.
const fn key(
    code: KeyCode,
    modifiers: KeyModifiers,
    context: Context,
    command: Command,
    help_key: &'static str,
) -> Binding {
    Binding {
        code,
        modifiers,
        context,
        command,
        help_key,
    }
}

/// The text of a key for the help list, for example `Ctrl+S` or `F5`.
pub fn label(code: KeyCode, modifiers: KeyModifiers) -> String {
    let base = match code {
        KeyCode::Char(' ') => "Space".to_owned(),
        // `a` and `A` are different keys, so only a key with Ctrl is always in upper case.
        KeyCode::Char(character) if modifiers.contains(KeyModifiers::CONTROL) => {
            character.to_ascii_uppercase().to_string()
        }
        KeyCode::Char(character) => character.to_string(),
        KeyCode::F(number) => format!("F{number}"),
        KeyCode::Esc => "Esc".to_owned(),
        KeyCode::Enter => "Enter".to_owned(),
        KeyCode::Tab => "Tab".to_owned(),
        KeyCode::BackTab => "Shift+Tab".to_owned(),
        KeyCode::Left => "Left".to_owned(),
        KeyCode::Right => "Right".to_owned(),
        KeyCode::Up => "Up".to_owned(),
        KeyCode::Down => "Down".to_owned(),
        other => format!("{other:?}"),
    };
    if modifiers.contains(KeyModifiers::CONTROL) {
        format!("Ctrl+{base}")
    } else {
        base
    }
}

/// The one form of a key that terminals send in different forms. A capital letter or a sign can
/// come with or without `Shift`, and `Shift+Tab` has its own code.
pub fn normal(code: KeyCode, modifiers: KeyModifiers) -> (KeyCode, KeyModifiers) {
    let plain = modifiers - KeyModifiers::SHIFT;
    match code {
        KeyCode::BackTab => (KeyCode::BackTab, plain),
        KeyCode::Tab if modifiers.contains(KeyModifiers::SHIFT) => (KeyCode::BackTab, plain),
        KeyCode::Char(character) if modifiers == KeyModifiers::SHIFT => {
            (KeyCode::Char(character.to_ascii_uppercase()), plain)
        }
        _ => (code, modifiers),
    }
}

/// The command of a key in one of the contexts. The contexts are tried in order.
pub fn find(code: KeyCode, modifiers: KeyModifiers, contexts: &[Context]) -> Option<Command> {
    let key = normal(code, modifiers);
    contexts.iter().find_map(|context| {
        BINDINGS
            .iter()
            .find(|binding| {
                binding.context == *context && normal(binding.code, binding.modifiers) == key
            })
            .map(|binding| binding.command)
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn no_context_has_the_same_key_two_times() {
        let mut seen = HashSet::new();
        for binding in BINDINGS {
            let key = (normal(binding.code, binding.modifiers), binding.context);
            assert!(seen.insert(key), "{key:?}");
        }
    }

    #[test]
    fn every_help_key_is_a_translation_key() {
        for binding in BINDINGS {
            assert!(
                binding.help_key.starts_with("tui.action."),
                "{}",
                binding.help_key
            );
        }
    }

    #[test]
    fn a_key_works_in_each_form_that_a_terminal_sends() {
        let shift = KeyModifiers::SHIFT;
        let outside = &[Context::Outside, Context::Global];
        for (code, modifiers, command) in [
            (KeyCode::Char('?'), KeyModifiers::NONE, Command::OpenHelp),
            (KeyCode::Char('?'), shift, Command::OpenHelp),
            (KeyCode::BackTab, shift, Command::PreviousPanel),
            (KeyCode::Tab, shift, Command::PreviousPanel),
        ] {
            assert_eq!(find(code, modifiers, outside), Some(command), "{code:?}");
        }
        for (code, modifiers) in [
            (KeyCode::Char('A'), KeyModifiers::NONE),
            (KeyCode::Char('A'), shift),
            (KeyCode::Char('a'), shift),
        ] {
            assert_eq!(find(code, modifiers, &[TREE]), Some(Command::NewFolder));
        }
    }

    #[test]
    fn the_first_matching_context_wins() {
        let global = find(
            KeyCode::Esc,
            KeyModifiers::NONE,
            &[Context::Dialog, Context::Global],
        );
        assert_eq!(global, Some(Command::CloseOverlay));
        assert_eq!(
            find(KeyCode::Char('x'), KeyModifiers::NONE, &[Context::Global]),
            None
        );
    }
}
