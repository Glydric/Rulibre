use std::path::Path;

use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};

use rulibre_core::config;
use rulibre_core::importer::Library;
use rulibre_core::scanner;

use crate::app::{App, Mode};

#[derive(Default)]
pub(crate) struct ImportState {
    pub(crate) input: String,
    pub(crate) error: String,
}

pub fn draw(app: &App, frame: &mut Frame) {
    let area = frame.area();

    let box_width = 70u16.min(area.width.saturating_sub(4));
    let box_height = 8u16;
    let x = area.x + (area.width.saturating_sub(box_width)) / 2;
    let y = area.y + (area.height.saturating_sub(box_height)) / 2;
    let box_area = Rect::new(x, y, box_width, box_height);

    frame.render_widget(Clear, box_area);

    let block = Block::default()
        .title(" Import a book ")
        .borders(Borders::ALL)
        .border_style(Style::new().fg(Color::LightBlue));

    let inner = block.inner(box_area);
    frame.render_widget(block, box_area);

    let input_line = Line::from(vec![
        Span::raw(&app.import.input),
        Span::styled("█", Style::new().fg(Color::Yellow)),
    ]);
    frame.render_widget(Paragraph::new(input_line), inner);

    let message = if app.import.error.is_empty() {
        "Path to an EPUB, PDF, MOBI… — Rulibre copies it into the library".to_string()
    } else {
        app.import.error.clone()
    };
    let color = if app.import.error.is_empty() {
        Color::Gray
    } else {
        Color::Red
    };
    let message_area = Rect::new(inner.x, inner.y + 2, inner.width, 1);
    frame.render_widget(
        Paragraph::new(Span::styled(message, Style::new().fg(color))),
        message_area,
    );

    let hint_area = Rect::new(
        inner.x,
        inner.y + inner.height.saturating_sub(1),
        inner.width,
        1,
    );
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("enter", Style::new().fg(Color::Yellow).bold()),
            Span::raw(" import  "),
            Span::styled("esc", Style::new().fg(Color::Yellow).bold()),
            Span::raw(" cancel"),
        ])),
        hint_area,
    );
}

/// Opens the import prompt. Only needs an open library: Rulibre writes the
/// library itself, so no Calibre installation is involved.
pub fn enter(app: &mut App) {
    if app.library_path.is_none() {
        app.notification
            .set(Err("Open a library first (press s).".to_string()));
        return;
    }
    app.import.input.clear();
    app.import.error.clear();
    app.mode = Mode::Import;
}

pub fn handle_key(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Esc => {
            app.mode = Mode::Normal;
        }
        KeyCode::Backspace => {
            app.import.input.pop();
            app.import.error.clear();
        }
        KeyCode::Char(c) => {
            app.import.input.push(c);
            app.import.error.clear();
        }
        KeyCode::Enter => submit(app),
        _ => {}
    }
}

fn submit(app: &mut App) {
    let path = config::sanitize_path(&app.import.input);
    if path.is_empty() {
        app.import.error = "No path provided.".to_string();
        return;
    }
    let Some(library) = app.library_path.clone() else {
        app.import.error = "Library is not open.".to_string();
        return;
    };

    let mut library = match Library::open(Path::new(&library)) {
        Ok(library) => library,
        Err(err) => {
            app.import.error = err;
            return;
        }
    };
    match library.import(Path::new(&path)) {
        Ok(book) => {
            app.mode = Mode::Normal;
            rescan(app);
            app.notification.set(Ok(book.message()));
        }
        Err(err) => app.import.error = err,
    }
}

/// Rescan the open library, keeping the selection on the same book when it
/// still exists. Used after an import changed the library on disk.
pub fn rescan(app: &mut App) {
    let Some(path) = app.library_path.clone() else {
        return;
    };
    let selected = app
        .table_state
        .selected()
        .and_then(|i| app.filtered_books.get(i))
        .map(|b| b.path.clone());

    let books = scanner::scan_library(Path::new(&path));
    app.all_books = books;
    app.apply_filter();

    let restored = selected.and_then(|path| app.filtered_books.iter().position(|b| b.path == path));
    match restored.or(if app.filtered_books.is_empty() {
        None
    } else {
        Some(0)
    }) {
        Some(i) => {
            app.table_state.select(Some(i));
            app.scrollbar_state = app.scrollbar_state.position(i);
        }
        None => app.table_state.select(None),
    }
}
