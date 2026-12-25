//! Interactive terminal UI showing live codes and countdowns.

use std::io;
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use easy2fa_core::{OtpKind, Vault, now};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Gauge, List, ListItem, ListState, Paragraph};
use ratatui::{Frame, Terminal};

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Normal,
    Search,
    Add,
    ConfirmDelete,
}

struct App<'a> {
    vault: Vault,
    password: &'a str,
    list_state: ListState,
    search: String,
    input: String,
    mode: Mode,
    message: Option<String>,
    should_quit: bool,
}

impl<'a> App<'a> {
    fn new(vault: Vault, password: &'a str) -> Self {
        let mut list_state = ListState::default();
        list_state.select(if vault.is_empty() { None } else { Some(0) });
        Self {
            vault,
            password,
            list_state,
            search: String::new(),
            input: String::new(),
            mode: Mode::Normal,
            message: None,
            should_quit: false,
        }
    }

    fn filtered_indices(&self) -> Vec<usize> {
        let needle = self.search.to_lowercase();
        self.vault
            .accounts()
            .iter()
            .enumerate()
            .filter(|(_, account)| {
                needle.is_empty()
                    || account.display_name().to_lowercase().contains(&needle)
                    || account.issuer.to_lowercase().contains(&needle)
                    || account.label.to_lowercase().contains(&needle)
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn selected_account_id(&self) -> Option<String> {
        let indices = self.filtered_indices();
        let pos = self.list_state.selected()?;
        indices
            .get(pos)
            .and_then(|&i| self.vault.accounts().get(i))
            .map(|a| a.id.clone())
    }

    fn move_selection(&mut self, delta: isize) {
        let len = self.filtered_indices().len();
        if len == 0 {
            self.list_state.select(None);
            return;
        }
        let current = self.list_state.selected().unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(len as isize) as usize;
        self.list_state.select(Some(next));
    }

    fn copy_current(&mut self) {
        let Some(id) = self.selected_account_id() else {
            self.message = Some("No account selected".into());
            return;
        };
        match self.vault.consume(&id, now()) {
            Ok(code) => {
                let value = code.value.clone();
                match copy_clipboard(&value) {
                    Ok(()) => {
                        self.message = Some(format!("Copied {value} to clipboard"));
                        if matches!(
                            self.vault.get(&id).map(|a| a.otp.kind),
                            Ok(OtpKind::Hotp { .. })
                        ) && let Err(err) = self.vault.save(self.password)
                        {
                            self.message = Some(format!("Copy succeeded, save failed: {err}"));
                        }
                    }
                    Err(err) => {
                        self.message = Some(format!("Clipboard unavailable ({err}); code: {value}"))
                    }
                }
            }
            Err(err) => self.message = Some(err.to_string()),
        }
    }

    fn submit_add(&mut self) {
        let uri = self.input.trim().to_owned();
        if uri.is_empty() {
            self.mode = Mode::Normal;
            return;
        }
        match self.vault.add_from_uri(&uri) {
            Ok(account) => match self.vault.save(self.password) {
                Ok(()) => {
                    self.message = Some(format!("Added {}", account.display_name()));
                    self.input.clear();
                    self.mode = Mode::Normal;
                }
                Err(err) => self.message = Some(format!("Save failed: {err}")),
            },
            Err(err) => self.message = Some(format!("Invalid URI: {err}")),
        }
    }

    fn confirm_delete(&mut self) {
        let Some(id) = self.selected_account_id() else {
            self.mode = Mode::Normal;
            return;
        };
        match self.vault.remove(&id) {
            Ok(account) => match self.vault.save(self.password) {
                Ok(()) => {
                    self.message = Some(format!("Removed {}", account.display_name()));
                    let len = self.filtered_indices().len();
                    self.list_state
                        .select(if len == 0 { None } else { Some(0) });
                }
                Err(err) => self.message = Some(format!("Save failed: {err}")),
            },
            Err(err) => self.message = Some(err.to_string()),
        }
        self.mode = Mode::Normal;
    }

    fn handle_key(&mut self, key: event::KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        match self.mode {
            Mode::Normal => match key.code {
                KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
                KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
                KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
                KeyCode::Char('c') | KeyCode::Enter => self.copy_current(),
                KeyCode::Char('/') => {
                    self.mode = Mode::Search;
                    self.input = self.search.clone();
                }
                KeyCode::Char('a') => {
                    self.mode = Mode::Add;
                    self.input.clear();
                }
                KeyCode::Char('d') if self.selected_account_id().is_some() => {
                    self.mode = Mode::ConfirmDelete;
                }
                KeyCode::Char('d') => {}
                _ => {}
            },
            Mode::Search => match key.code {
                KeyCode::Esc => {
                    self.search.clear();
                    self.mode = Mode::Normal;
                    self.list_state.select(Some(0));
                }
                KeyCode::Enter => {
                    self.search = self.input.clone();
                    self.mode = Mode::Normal;
                    self.list_state.select(Some(0));
                }
                KeyCode::Backspace => {
                    self.input.pop();
                    self.search = self.input.clone();
                    self.list_state.select(Some(0));
                }
                KeyCode::Char(c) => {
                    self.input.push(c);
                    self.search = self.input.clone();
                    self.list_state.select(Some(0));
                }
                _ => {}
            },
            Mode::Add => match key.code {
                KeyCode::Esc => {
                    self.mode = Mode::Normal;
                    self.input.clear();
                }
                KeyCode::Enter => self.submit_add(),
                KeyCode::Backspace => {
                    self.input.pop();
                }
                KeyCode::Char(c) => self.input.push(c),
                _ => {}
            },
            Mode::ConfirmDelete => match key.code {
                KeyCode::Esc | KeyCode::Char('n') => self.mode = Mode::Normal,
                KeyCode::Char('y') | KeyCode::Enter => self.confirm_delete(),
                _ => {}
            },
        }
    }
}

fn copy_clipboard(text: &str) -> AnyResult<()> {
    let mut clipboard = arboard::Clipboard::new()?;
    clipboard.set_text(text)?;
    Ok(())
}

pub fn run(vault: Vault, password: &str) -> AnyResult<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_loop(&mut terminal, vault, password);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    result
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    vault: Vault,
    password: &str,
) -> AnyResult<()> {
    let mut app = App::new(vault, password);
    while !app.should_quit {
        terminal.draw(|frame| draw(frame, &mut app))?;
        if event::poll(Duration::from_millis(200))?
            && let Event::Key(key) = event::read()?
        {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                break;
            }
            app.handle_key(key);
        }
    }
    Ok(())
}

fn centered_rect(percent_x: u16, height: u16, area: Rect) -> Rect {
    let width = area.width.saturating_mul(percent_x) / 100;
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    Rect::new(x, y, width.min(area.width), height.min(area.height))
}

fn draw(frame: &mut Frame, app: &mut App) {
    let chunks = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(3),
        Constraint::Length(3),
    ])
    .split(frame.area());

    let title = Paragraph::new(Line::from(vec![
        Span::styled(
            " easy2fa ",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  ↑/↓ select  c/Enter copy  / search  a add  d delete  q quit"),
    ]))
    .block(Block::default().borders(Borders::ALL));
    frame.render_widget(title, chunks[0]);

    let timestamp = now();
    let indices = app.filtered_indices();
    let items: Vec<ListItem> = indices
        .iter()
        .filter_map(|&i| {
            let account = app.vault.accounts().get(i)?;
            let code = account.otp.code(timestamp).ok()?;
            let remaining = code.remaining.unwrap_or(0);
            let countdown = if code.remaining.is_some() {
                format!("{remaining:>2}s")
            } else {
                "HOTP".to_string()
            };
            let line = Line::from(vec![
                Span::styled(
                    format!("{:<18}", account.issuer),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!("{:<26} ", account.label)),
                Span::styled(
                    format!("{:<6}", account.kind_name()),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(
                    format!("{:>10}", code.value),
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  {countdown:>5}"),
                    Style::default().fg(Color::Yellow),
                ),
            ]);
            Some(ListItem::new(line))
        })
        .collect();

    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(
                    " Accounts ({}/{}) ",
                    indices.len(),
                    app.vault.accounts().len()
                ))
                .borders(Borders::ALL),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Blue)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");
    frame.render_stateful_widget(list, chunks[1], &mut app.list_state);

    // Progress bar for the shortest remaining time window.
    let shortest = indices
        .iter()
        .filter_map(|&i| app.vault.accounts().get(i))
        .filter_map(|a| {
            let period = a.otp.kind.period()?;
            Some((period - timestamp % period, period))
        })
        .min_by_key(|(remaining, _)| *remaining);
    let (ratio, label) = match shortest {
        Some((remaining, period)) => (
            remaining as f64 / period as f64,
            format!("Next rotation in {remaining}s"),
        ),
        None => (0.0, "Counter-based codes do not expire".to_string()),
    };
    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(Color::Cyan))
        .ratio(ratio)
        .label(label);
    let footer = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).split(chunks[2]);
    frame.render_widget(gauge, footer[0]);

    let status = app.message.clone().unwrap_or_else(|| {
        if app.search.is_empty() {
            "Ready".to_string()
        } else {
            format!("Filter: {}", app.search)
        }
    });
    frame.render_widget(Paragraph::new(status), footer[1]);

    match app.mode {
        Mode::Add => {
            let area = centered_rect(80, 5, frame.area());
            frame.render_widget(Clear, area);
            let popup = Paragraph::new(app.input.as_str()).block(
                Block::default()
                    .title(" Add account — paste otpauth:// URI (Enter to save, Esc to cancel) ")
                    .borders(Borders::ALL),
            );
            frame.render_widget(popup, area);
            frame.set_cursor_position((area.x + 1 + app.input.len() as u16, area.y + 1));
        }
        Mode::Search => {
            let area = centered_rect(60, 3, frame.area());
            frame.render_widget(Clear, area);
            let popup = Paragraph::new(app.input.as_str()).block(
                Block::default()
                    .title(" Search (Enter to apply, Esc to clear) ")
                    .borders(Borders::ALL),
            );
            frame.render_widget(popup, area);
            frame.set_cursor_position((area.x + 1 + app.input.len() as u16, area.y + 1));
        }
        Mode::ConfirmDelete => {
            let area = centered_rect(50, 3, frame.area());
            frame.render_widget(Clear, area);
            let name = app
                .selected_account_id()
                .and_then(|id| app.vault.get(&id).ok().map(|a| a.display_name()))
                .unwrap_or_default();
            let popup = Paragraph::new(format!("Delete {name}? [y/N]"))
                .block(Block::default().title(" Confirm ").borders(Borders::ALL));
            frame.render_widget(popup, area);
        }
        Mode::Normal => {}
    }
}
