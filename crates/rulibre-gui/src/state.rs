use leptos::prelude::*;

use crate::types::{Book, Device, Metadata};

/// Top-level screen. Drives both key dispatch (`keys.rs`) and layout (`app.rs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Setup,
    Library,
    Convert,
    Settings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    #[default]
    Grid,
    List,
}

impl ViewMode {
    pub fn toggled(self) -> Self {
        match self {
            ViewMode::Grid => ViewMode::List,
            ViewMode::List => ViewMode::Grid,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    #[default]
    Author,
    Title,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContextMenuData {
    pub x: i32,
    pub y: i32,
    pub book: Book,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u32,
    pub result: Result<String, String>,
}

/// Window-level UI state: which screen, how the library is shown, overlays.
#[derive(Clone, Copy)]
pub struct UiState {
    pub mode: RwSignal<Mode>,
    pub view: RwSignal<ViewMode>,
    pub inspector_open: RwSignal<bool>,
    pub context_menu: RwSignal<Option<ContextMenuData>>,
    pub notice: RwSignal<Option<Notice>>,
    /// Panel widths in CSS pixels, persisted across launches.
    pub sidebar_width: RwSignal<f64>,
    pub inspector_width: RwSignal<f64>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            mode: RwSignal::new(Mode::Library),
            view: RwSignal::new(ViewMode::default()),
            inspector_open: RwSignal::new(true),
            context_menu: RwSignal::new(None),
            notice: RwSignal::new(None),
            sidebar_width: RwSignal::new(SIDEBAR_WIDTH.load()),
            inspector_width: RwSignal::new(INSPECTOR_WIDTH.load()),
        }
    }
}

/// A resizable panel's allowed widths and where its chosen width is persisted.
#[derive(Clone, Copy, Debug)]
pub struct PanelWidth {
    pub min: f64,
    pub max: f64,
    pub default: f64,
    storage_key: &'static str,
}

impl PanelWidth {
    pub fn clamp(&self, width: f64) -> f64 {
        width.clamp(self.min, self.max)
    }

    /// The saved width, or the default when nothing valid was saved.
    pub fn load(&self) -> f64 {
        local_storage()
            .and_then(|s| s.get_item(self.storage_key).ok()?)
            .and_then(|v| v.parse::<f64>().ok())
            .map_or(self.default, |w| self.clamp(w))
    }

    pub fn save(&self, width: f64) {
        if let Some(storage) = local_storage() {
            let _ = storage.set_item(self.storage_key, &width.to_string());
        }
    }
}

pub const SIDEBAR_WIDTH: PanelWidth = PanelWidth {
    min: 180.0,
    max: 420.0,
    default: 232.0,
    storage_key: "rulibre.sidebar-width",
};

pub const INSPECTOR_WIDTH: PanelWidth = PanelWidth {
    min: 280.0,
    max: 560.0,
    default: 340.0,
    storage_key: "rulibre.inspector-width",
};

fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

impl UiState {
    /// Shows a toast for 3s; a newer toast is never cleared by an older timer.
    pub fn notify(&self, result: Result<String, String>) {
        let id = self
            .notice
            .get_untracked()
            .map_or(0, |n| n.id.wrapping_add(1));
        self.notice.set(Some(Notice { id, result }));
        let notice = self.notice;
        wasm_bindgen_futures::spawn_local(async move {
            gloo_timers::future::TimeoutFuture::new(3000).await;
            if notice.get_untracked().is_some_and(|n| n.id == id) {
                notice.set(None);
            }
        });
    }
}

/// The scanned library plus everything that narrows or orders it.
#[derive(Clone, Copy)]
pub struct LibraryState {
    pub path: RwSignal<Option<String>>,
    pub loading: RwSignal<bool>,
    pub books: RwSignal<Vec<Book>>,
    pub query: RwSignal<String>,
    pub format_filter: RwSignal<Option<String>>,
    pub author_filter: RwSignal<Option<String>>,
    pub sort: RwSignal<SortKey>,
    /// Selected book, tracked by path so filtering never shifts it.
    pub selected: RwSignal<Option<String>>,
    /// True while book files are dragged over the library view.
    pub drop_hover: RwSignal<bool>,
    pub filtered: Memo<Vec<Book>>,
}

impl Default for LibraryState {
    fn default() -> Self {
        let books = RwSignal::new(Vec::new());
        let query = RwSignal::new(String::new());
        let format_filter = RwSignal::new(None);
        let author_filter = RwSignal::new(None);
        let sort = RwSignal::new(SortKey::default());
        let filtered = Memo::new(move |_| {
            let filter = Filter {
                query: query.get().to_lowercase(),
                format: format_filter.get(),
                author: author_filter.get(),
            };
            let mut shown: Vec<Book> = books.with(|all: &Vec<Book>| {
                all.iter().filter(|b| filter.matches(b)).cloned().collect()
            });
            sort_books(&mut shown, sort.get());
            shown
        });
        Self {
            path: RwSignal::new(None),
            loading: RwSignal::new(false),
            books,
            query,
            format_filter,
            author_filter,
            sort,
            selected: RwSignal::new(None),
            drop_hover: RwSignal::new(false),
            filtered,
        }
    }
}

impl LibraryState {
    pub fn load(&self, path: String, books: Vec<Book>) {
        self.selected.set(books.first().map(|b| b.path.clone()));
        self.books.set(books);
        self.path.set(Some(path));
        self.clear_filters();
    }

    pub fn selected_book(&self) -> Option<Book> {
        let path = self.selected.get()?;
        self.books
            .with(|books| books.iter().find(|b| b.path == path).cloned())
    }

    pub fn select(&self, book: &Book) {
        self.selected.set(Some(book.path.clone()));
    }

    pub fn has_filters(&self) -> bool {
        !self.query.get().is_empty()
            || self.format_filter.get().is_some()
            || self.author_filter.get().is_some()
    }

    pub fn clear_filters(&self) {
        self.query.set(String::new());
        self.format_filter.set(None);
        self.author_filter.set(None);
    }

    /// Moves the selection by `delta` within the visible books, clamped to the ends.
    /// Returns whether the selection changed.
    pub fn move_selection(&self, delta: isize) -> bool {
        let shown = self.filtered.get_untracked();
        let Some(last) = shown.len().checked_sub(1) else {
            return false;
        };
        let current = self.selected.get_untracked();
        let index = current
            .as_ref()
            .and_then(|path| shown.iter().position(|b| &b.path == path));
        let next = match index {
            Some(i) => i.saturating_add_signed(delta).min(last),
            None => 0,
        };
        let path = shown[next].path.clone();
        let changed = current.as_ref() != Some(&path);
        self.selected.set(Some(path));
        changed
    }

    /// Keeps the selection on a visible book after the filters change.
    pub fn ensure_selection_visible(&self) {
        let shown = self.filtered.get_untracked();
        let selected = self.selected.get_untracked();
        let visible = selected
            .as_ref()
            .is_some_and(|path| shown.iter().any(|b| &b.path == path));
        if !visible {
            self.selected.set(shown.first().map(|b| b.path.clone()));
        }
    }

    pub fn update_formats(&self, book_path: &str, formats: String) {
        self.books.update(|books| {
            if let Some(book) = books.iter_mut().find(|b| b.path == book_path) {
                book.formats = formats;
            }
        });
    }

    /// `(value, count)` pairs for the sidebar, sorted by value.
    pub fn facet(&self, key: impl Fn(&Book) -> Vec<String>) -> Vec<(String, usize)> {
        let mut counts: Vec<(String, usize)> = Vec::new();
        self.books.with(|books| {
            for value in books.iter().flat_map(&key) {
                bump(&mut counts, value);
            }
        });
        counts.sort_by_key(|(value, _)| value.to_lowercase());
        counts
    }
}

fn bump(counts: &mut Vec<(String, usize)>, value: String) {
    match counts.iter_mut().find(|(v, _)| *v == value) {
        Some((_, count)) => *count += 1,
        None => counts.push((value, 1)),
    }
}

struct Filter {
    query: String,
    format: Option<String>,
    author: Option<String>,
}

impl Filter {
    fn matches(&self, book: &Book) -> bool {
        let format_ok = self.format.as_deref().is_none_or(|f| book.has_format(f));
        let author_ok = self.author.as_deref().is_none_or(|a| book.author == a);
        format_ok && author_ok && self.matches_query(book)
    }

    fn matches_query(&self, book: &Book) -> bool {
        self.query.is_empty()
            || book.author.to_lowercase().contains(&self.query)
            || book.title.to_lowercase().contains(&self.query)
            || book.formats.to_lowercase().contains(&self.query)
    }
}

fn sort_books(books: &mut [Book], key: SortKey) {
    match key {
        SortKey::Author => {
            books.sort_by_cached_key(|b| (b.author.to_lowercase(), b.title.to_lowercase()))
        }
        SortKey::Title => {
            books.sort_by_cached_key(|b| (b.title.to_lowercase(), b.author.to_lowercase()))
        }
    }
}

/// Metadata for the inspector, keyed by the book path it was loaded for so a
/// slow response never shows up under a different selection.
#[derive(Clone, Copy)]
pub struct DetailState {
    pub loaded: RwSignal<Option<(String, Metadata)>>,
}

impl Default for DetailState {
    fn default() -> Self {
        Self {
            loaded: RwSignal::new(None),
        }
    }
}

impl DetailState {
    pub fn for_book(&self, path: &str) -> Option<Metadata> {
        self.loaded.with(|loaded| {
            loaded
                .as_ref()
                .filter(|(p, _)| p == path)
                .map(|(_, meta)| meta.clone())
        })
    }
}

#[derive(Clone, Debug)]
pub struct ConvertTarget {
    pub format: String,
    pub tool: String,
}

#[derive(Clone, Copy)]
pub struct ConvertState {
    pub book: RwSignal<Option<Book>>,
    pub targets: RwSignal<Vec<ConvertTarget>>,
    pub selected: RwSignal<usize>,
    pub busy: RwSignal<bool>,
    pub error: RwSignal<Option<String>>,
}

impl Default for ConvertState {
    fn default() -> Self {
        Self {
            book: RwSignal::new(None),
            targets: RwSignal::new(Vec::new()),
            selected: RwSignal::new(0),
            busy: RwSignal::new(false),
            error: RwSignal::new(None),
        }
    }
}

impl ConvertState {
    pub fn selected_target(&self) -> Option<ConvertTarget> {
        let i = self.selected.get_untracked();
        self.targets.with_untracked(|t| t.get(i).cloned())
    }

    pub fn step(&self, delta: isize) {
        let len = self.targets.with_untracked(Vec::len);
        if len == 0 {
            return;
        }
        let i = self.selected.get_untracked() as isize + delta;
        self.selected.set(i.rem_euclid(len as isize) as usize);
    }
}

#[derive(Clone, Copy)]
pub struct SetupState {
    pub input: RwSignal<String>,
    pub error: RwSignal<Option<String>>,
    pub busy: RwSignal<bool>,
    pub dragging: RwSignal<bool>,
}

impl Default for SetupState {
    fn default() -> Self {
        Self {
            input: RwSignal::new(String::new()),
            error: RwSignal::new(None),
            busy: RwSignal::new(false),
            dragging: RwSignal::new(false),
        }
    }
}

#[derive(Clone, Copy)]
pub struct DeviceState {
    pub connected: RwSignal<Option<Device>>,
    /// Path of the book currently being copied, if any.
    pub sending: RwSignal<Option<String>>,
    pub drop_hover: RwSignal<bool>,
}

impl Default for DeviceState {
    fn default() -> Self {
        Self {
            connected: RwSignal::new(None),
            sending: RwSignal::new(None),
            drop_hover: RwSignal::new(false),
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct AppState {
    pub ui: UiState,
    pub library: LibraryState,
    pub detail: DetailState,
    pub convert: ConvertState,
    pub setup: SetupState,
    pub device: DeviceState,
}
