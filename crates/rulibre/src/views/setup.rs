use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

use rulibre_core::config;
use rulibre_core::importer::{self, Library};
use rulibre_core::scanner;

use crate::app::{App, Mode};

#[derive(Default)]
pub(crate) struct SetupState {
    pub(crate) input: String,
    pub(crate) error: String,
}

pub fn draw(app: &App, frame: &mut Frame) {
    let area = frame.area();

    // Center a box: 60 wide, 7 tall
    let box_width = 60u16.min(area.width.saturating_sub(4));
    let box_height = 7u16;
    let x = area.x + (area.width.saturating_sub(box_width)) / 2;
    let y = area.y + (area.height.saturating_sub(box_height)) / 2;
    let box_area = Rect::new(x, y, box_width, box_height);

    let block = Block::default()
        .title(" Enter library path (Calibre library or an empty folder) ")
        .borders(Borders::ALL)
        .border_style(Style::new().fg(Color::LightBlue));

    let inner = block.inner(box_area);
    frame.render_widget(block, box_area);

    // Input line with cursor
    let input_line = Line::from(vec![
        Span::raw(&app.setup.input),
        Span::styled("█", Style::new().fg(Color::Yellow)),
    ]);
    frame.render_widget(Paragraph::new(input_line), inner);

    // Error message below input
    if !app.setup.error.is_empty() {
        let err_area = Rect::new(inner.x, inner.y + 2, inner.width, 1);
        frame.render_widget(
            Paragraph::new(Span::styled(&app.setup.error, Style::new().fg(Color::Red))),
            err_area,
        );
    }

    // Hint at bottom of box
    let hint_area = Rect::new(
        inner.x,
        inner.y + inner.height.saturating_sub(1),
        inner.width,
        1,
    );
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("enter", Style::new().fg(Color::Yellow).bold()),
            Span::raw(" open  "),
            Span::styled("ctrl-n", Style::new().fg(Color::Yellow).bold()),
            Span::raw(" new library  "),
            Span::styled("esc", Style::new().fg(Color::Yellow).bold()),
            Span::raw(" quit"),
        ])),
        hint_area,
    );
}

/// Returns `true` if the app should quit.
pub fn handle_key(app: &mut App, code: KeyCode, ctrl: bool) -> bool {
    match code {
        KeyCode::Esc => return true,
        // `ctrl-n` creates an empty library in the folder, so Rulibre is usable
        // with no Calibre installation at all.
        KeyCode::Char('n') if ctrl => create_library(app),
        KeyCode::Backspace => {
            app.setup.input.pop();
            app.setup.error.clear();
        }
        KeyCode::Char(c) => {
            app.setup.input.push(c);
            app.setup.error.clear();
        }
        KeyCode::Enter => {
            let path = config::sanitize_path(&app.setup.input);
            if path.is_empty() {
                app.setup.error = "No path provided.".to_string();
            } else {
                let p = std::path::Path::new(&path);
                if !p.is_dir() {
                    app.setup.error = format!("Path does not exist: {path}");
                } else if !config::is_calibre_library(p) {
                    app.setup.error =
                        "No metadata.db here — press ctrl-n to create a new library.".to_string();
                } else {
                    open_library(app);
                }
            }
        }
        _ => {}
    }
    false
}

/// Creates an empty library in the folder typed into the setup prompt.
fn create_library(app: &mut App) {
    let path = config::sanitize_path(&app.setup.input);
    if path.is_empty() {
        app.setup.error = "No path provided.".to_string();
        return;
    }
    let target = std::path::Path::new(&path);
    if !importer::can_create_library(target) {
        app.setup.error = format!(
            "{} is not an empty folder (or already holds a library)",
            target.display()
        );
        return;
    }
    if let Err(err) = Library::create(target) {
        app.setup.error = err;
        return;
    }
    app.setup.input = path;
    app.setup.error.clear();
    open_library(app);
}

/// Saves the typed path and loads it, once it is known to be a library.
fn open_library(app: &mut App) {
    let path = config::sanitize_path(&app.setup.input);
    let p = std::path::Path::new(&path);
    let cfg = config::Config {
        library_path: path.clone(),
    };
    cfg.save();
    let books = scanner::scan_library(p);
    let len = books.len();
    app.filtered_books = books.clone();
    app.all_books = books;
    app.scrollbar_state = ratatui::widgets::ScrollbarState::new(len.saturating_sub(1));
    app.table_state = ratatui::widgets::TableState::default();
    if len > 0 {
        app.table_state.select(Some(0));
    }
    app.library_path = Some(path);
    app.mode = Mode::Normal;
}
