use anyhow::Result;
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    },
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use devsweep_core::cleaner::{delete_artifact, DeleteMode};
use devsweep_core::rules::{format_age, format_size, ArtifactKind, Ecosystem};
use devsweep_core::scanner::{scan_directory, Artifact, ScanOptions, ScanProgress, ScanResult};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState, Wrap},
    Frame, Terminal,
};
use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SortBy {
    SizeDesc,
    AgeDesc,
    NameAsc,
    EcosystemAsc,
}

impl SortBy {
    fn next(self) -> Self {
        match self {
            Self::SizeDesc => Self::AgeDesc,
            Self::AgeDesc => Self::NameAsc,
            Self::NameAsc => Self::EcosystemAsc,
            Self::EcosystemAsc => Self::SizeDesc,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::SizeDesc => "Size ↓",
            Self::AgeDesc => "Age ↓",
            Self::NameAsc => "Path ↑",
            Self::EcosystemAsc => "Ecosystem",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Mode {
    Scanning,
    Normal,
    Search,
    ConfirmDelete,
    Deleting,
}

struct DeleteUpdate {
    done_count: usize,
    total_count: usize,
    freed_bytes: u64,
    removed_paths: Vec<PathBuf>,
    errors: Vec<String>,
    finished: bool,
}

struct App {
    root: PathBuf,
    delete_mode: DeleteMode,
    mode: Mode,
    artifacts: Vec<Artifact>,
    filtered_indices: Vec<usize>,
    selected_paths: HashSet<PathBuf>,
    table_state: TableState,
    sort_by: SortBy,
    search_query: String,
    scan_progress: Arc<ScanProgress>,
    scan_rx: Option<Receiver<ScanResult>>,
    delete_rx: Option<Receiver<DeleteUpdate>>,
    delete_progress: (usize, usize),
    scan_elapsed: Option<Duration>,
    total_freed_bytes: u64,
    status_message: Option<String>,
    tick: usize,
}

impl App {
    fn new(root: PathBuf, options: ScanOptions, delete_mode: DeleteMode) -> Self {
        let progress = ScanProgress::new();
        let (tx, rx) = mpsc::channel();
        let scan_root = root.clone();
        let progress_clone = Arc::clone(&progress);

        thread::spawn(move || {
            let result = scan_directory(&scan_root, &options, Some(progress_clone));
            let _ = tx.send(result);
        });

        Self {
            root,
            delete_mode,
            mode: Mode::Scanning,
            artifacts: Vec::new(),
            filtered_indices: Vec::new(),
            selected_paths: HashSet::new(),
            table_state: TableState::default(),
            sort_by: SortBy::SizeDesc,
            search_query: String::new(),
            scan_progress: progress,
            scan_rx: Some(rx),
            delete_rx: None,
            delete_progress: (0, 0),
            scan_elapsed: None,
            total_freed_bytes: 0,
            status_message: None,
            tick: 0,
        }
    }

    fn rebuild_view(&mut self) {
        let query = self.search_query.to_ascii_lowercase();
        let mut indices: Vec<usize> = self
            .artifacts
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                if query.is_empty() {
                    return true;
                }
                a.path
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .contains(&query)
                    || a.ecosystem.label().to_ascii_lowercase().contains(&query)
                    || a.project_name.to_ascii_lowercase().contains(&query)
            })
            .map(|(i, _)| i)
            .collect();

        match self.sort_by {
            SortBy::SizeDesc => {
                indices.sort_by(|&a, &b| {
                    self.artifacts[b]
                        .size_bytes
                        .cmp(&self.artifacts[a].size_bytes)
                });
            }
            SortBy::AgeDesc => {
                indices
                    .sort_by(|&a, &b| self.artifacts[b].age_days.cmp(&self.artifacts[a].age_days));
            }
            SortBy::NameAsc => {
                indices.sort_by(|&a, &b| self.artifacts[a].path.cmp(&self.artifacts[b].path));
            }
            SortBy::EcosystemAsc => {
                indices.sort_by(|&a, &b| {
                    self.artifacts[a]
                        .ecosystem
                        .cmp(&self.artifacts[b].ecosystem)
                        .then_with(|| {
                            self.artifacts[b]
                                .size_bytes
                                .cmp(&self.artifacts[a].size_bytes)
                        })
                });
            }
        }

        self.filtered_indices = indices;
        if self.filtered_indices.is_empty() {
            self.table_state.select(None);
        } else {
            let current = self.table_state.selected().unwrap_or(0);
            self.table_state
                .select(Some(current.min(self.filtered_indices.len() - 1)));
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let len = self.filtered_indices.len();
        if len == 0 {
            return;
        }
        let current = self.table_state.selected().unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(len as isize) as usize;
        self.table_state.select(Some(next));
    }

    fn toggle_current(&mut self) {
        if let Some(row_idx) = self.table_state.selected() {
            if let Some(&art_idx) = self.filtered_indices.get(row_idx) {
                let path = self.artifacts[art_idx].path.clone();
                if !self.selected_paths.remove(&path) {
                    self.selected_paths.insert(path);
                }
            }
        }
    }

    fn toggle_select_all(&mut self) {
        let all_visible_selected = !self.filtered_indices.is_empty()
            && self
                .filtered_indices
                .iter()
                .all(|&i| self.selected_paths.contains(&self.artifacts[i].path));

        if all_visible_selected {
            for &i in &self.filtered_indices {
                self.selected_paths.remove(&self.artifacts[i].path);
            }
        } else {
            for &i in &self.filtered_indices {
                self.selected_paths.insert(self.artifacts[i].path.clone());
            }
        }
    }

    fn select_stale(&mut self, days: u64) {
        let mut count = 0usize;
        for &i in &self.filtered_indices {
            if self.artifacts[i].age_days >= days {
                self.selected_paths.insert(self.artifacts[i].path.clone());
                count += 1;
            }
        }
        self.status_message = Some(format!(
            "Selected {count} stale artifacts (>={days}d untouched)"
        ));
    }

    fn selected_stats(&self) -> (usize, u64) {
        let mut count = 0usize;
        let mut bytes = 0u64;
        for a in &self.artifacts {
            if self.selected_paths.contains(&a.path) {
                count += 1;
                bytes += a.size_bytes;
            }
        }
        (count, bytes)
    }

    fn total_reclaimable(&self) -> u64 {
        self.artifacts.iter().map(|a| a.size_bytes).sum()
    }

    fn start_deletion(&mut self) {
        let targets: Vec<Artifact> = self
            .artifacts
            .iter()
            .filter(|a| self.selected_paths.contains(&a.path))
            .cloned()
            .collect();

        if targets.is_empty() {
            self.mode = Mode::Normal;
            return;
        }

        let total = targets.len();
        self.delete_progress = (0, total);
        self.mode = Mode::Deleting;

        let mode = self.delete_mode;
        let (tx, rx) = mpsc::channel();
        self.delete_rx = Some(rx);

        thread::spawn(move || {
            let mut freed = 0u64;
            let mut removed = Vec::new();
            let mut errors = Vec::new();

            for (idx, artifact) in targets.into_iter().enumerate() {
                let outcome = delete_artifact(&artifact, mode);
                match outcome.result {
                    Ok(()) => {
                        freed += outcome.bytes_freed;
                        removed.push(outcome.path);
                    }
                    Err(e) => {
                        errors.push(format!("{}: {e}", outcome.path.display()));
                    }
                }
                let _ = tx.send(DeleteUpdate {
                    done_count: idx + 1,
                    total_count: total,
                    freed_bytes: freed,
                    removed_paths: Vec::new(),
                    errors: Vec::new(),
                    finished: false,
                });
            }

            let _ = tx.send(DeleteUpdate {
                done_count: total,
                total_count: total,
                freed_bytes: freed,
                removed_paths: removed,
                errors,
                finished: true,
            });
        });
    }

    fn poll_background(&mut self) {
        if let Some(ref rx) = self.scan_rx {
            if let Ok(result) = rx.try_recv() {
                self.artifacts = result.artifacts;
                self.scan_elapsed = Some(result.elapsed);
                self.scan_rx = None;
                self.mode = Mode::Normal;
                self.rebuild_view();
            }
        }

        if let Some(ref rx) = self.delete_rx {
            let mut finished_update = None;
            while let Ok(update) = rx.try_recv() {
                self.delete_progress = (update.done_count, update.total_count);
                if update.finished {
                    finished_update = Some(update);
                }
            }

            if let Some(done) = finished_update {
                self.delete_rx = None;
                let removed_set: HashSet<PathBuf> = done.removed_paths.into_iter().collect();
                if self.delete_mode != DeleteMode::DryRun {
                    self.artifacts.retain(|a| !removed_set.contains(&a.path));
                }
                for p in &removed_set {
                    self.selected_paths.remove(p);
                }
                self.total_freed_bytes += done.freed_bytes;
                let prefix = if self.delete_mode == DeleteMode::DryRun {
                    "[DRY-RUN] Would free"
                } else {
                    "Freed"
                };
                self.status_message = Some(if done.errors.is_empty() {
                    format!(
                        "{prefix} {} across {} directories!",
                        format_size(done.freed_bytes),
                        removed_set.len()
                    )
                } else {
                    format!(
                        "{prefix} {} ({} failed)",
                        format_size(done.freed_bytes),
                        done.errors.len()
                    )
                });
                self.mode = Mode::Normal;
                self.rebuild_view();
            }
        }
    }
}

pub fn run_tui(root: PathBuf, options: ScanOptions, delete_mode: DeleteMode) -> Result<()> {
    let root = root.canonicalize().unwrap_or(root);
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(root, options, delete_mode);
    let run_result = event_loop(&mut terminal, &mut app);

    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;

    run_result
}

fn event_loop(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, app: &mut App) -> Result<()> {
    loop {
        app.tick = app.tick.wrapping_add(1);
        app.poll_background();

        terminal.draw(|f| draw_ui(f, app))?;

        if event::poll(Duration::from_millis(80))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                    break;
                }

                match app.mode {
                    Mode::Scanning => {
                        if matches!(key.code, KeyCode::Char('q') | KeyCode::Esc) {
                            break;
                        }
                    }
                    Mode::Deleting => {}
                    Mode::Search => match key.code {
                        KeyCode::Esc => {
                            app.search_query.clear();
                            app.rebuild_view();
                            app.mode = Mode::Normal;
                        }
                        KeyCode::Enter => {
                            app.mode = Mode::Normal;
                        }
                        KeyCode::Backspace => {
                            app.search_query.pop();
                            app.rebuild_view();
                        }
                        KeyCode::Char(c) => {
                            app.search_query.push(c);
                            app.rebuild_view();
                        }
                        _ => {}
                    },
                    Mode::ConfirmDelete => match key.code {
                        KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                            app.start_deletion();
                        }
                        KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                            app.mode = Mode::Normal;
                        }
                        _ => {}
                    },
                    Mode::Normal => match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => break,
                        KeyCode::Down | KeyCode::Char('j') => app.move_selection(1),
                        KeyCode::Up | KeyCode::Char('k') => app.move_selection(-1),
                        KeyCode::PageDown => app.move_selection(10),
                        KeyCode::PageUp => app.move_selection(-10),
                        KeyCode::Char(' ') => {
                            app.toggle_current();
                            app.move_selection(1);
                        }
                        KeyCode::Char('a') => app.toggle_select_all(),
                        KeyCode::Char('o') => app.select_stale(30),
                        KeyCode::Char('s') => {
                            app.sort_by = app.sort_by.next();
                            app.rebuild_view();
                        }
                        KeyCode::Char('/') => {
                            app.mode = Mode::Search;
                        }
                        KeyCode::Char('d') | KeyCode::Delete | KeyCode::Enter => {
                            let (sel_count, _) = app.selected_stats();
                            if sel_count == 0 {
                                app.toggle_current();
                            }
                            let (sel_count, _) = app.selected_stats();
                            if sel_count > 0 {
                                app.mode = Mode::ConfirmDelete;
                            }
                        }
                        _ => {}
                    },
                }
            }
        }
    }
    Ok(())
}

fn draw_ui(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(8),
            Constraint::Length(3),
        ])
        .split(f.area());

    draw_header(f, app, chunks[0]);
    draw_body(f, app, chunks[1]);
    draw_footer(f, app, chunks[2]);

    if app.mode == Mode::ConfirmDelete {
        draw_confirm_modal(f, app);
    } else if app.mode == Mode::Deleting {
        draw_deleting_modal(f, app);
    }
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let (sel_count, sel_bytes) = app.selected_stats();
    let mode_tag = match app.delete_mode {
        DeleteMode::Permanent => Span::styled(
            " PERMANENT ",
            Style::default().fg(Color::Black).bg(Color::Red),
        ),
        DeleteMode::Trash => Span::styled(
            " TRASH ",
            Style::default().fg(Color::Black).bg(Color::Green),
        ),
        DeleteMode::DryRun => Span::styled(
            " DRY-RUN ",
            Style::default().fg(Color::Black).bg(Color::Yellow),
        ),
    };

    let line1 = Line::from(vec![
        Span::styled(
            " devsweep ",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        mode_tag,
        Span::raw("  "),
        Span::styled(
            app.root.display().to_string(),
            Style::default().fg(Color::Gray),
        ),
    ]);

    let stats_line = if app.mode == Mode::Scanning {
        let spinner = SPINNER[app.tick % SPINNER.len()];
        let dirs = app.scan_progress.dirs_scanned.load(Ordering::Relaxed);
        let found = app.scan_progress.artifacts_found.load(Ordering::Relaxed);
        let bytes = app.scan_progress.total_bytes.load(Ordering::Relaxed);
        Line::from(vec![
            Span::styled(
                format!(" {spinner} Scanning... "),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!(
                "{dirs} dirs  |  {found} items  |  {} found",
                format_size(bytes)
            )),
        ])
    } else {
        let elapsed = app
            .scan_elapsed
            .map(|d| format!("{:.2}s", d.as_secs_f64()))
            .unwrap_or_default();
        Line::from(vec![
            Span::raw(" Reclaimable: "),
            Span::styled(
                format_size(app.total_reclaimable()),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  |  Selected: "),
            Span::styled(
                format!("{} ({sel_count})", format_size(sel_bytes)),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  |  Freed: "),
            Span::styled(
                format_size(app.total_freed_bytes),
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!("  |  Sort: {}  |  {elapsed}", app.sort_by.label())),
        ])
    };

    let header = Paragraph::new(vec![line1, stats_line]).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray)),
    );
    f.render_widget(header, area);
}

fn draw_body(f: &mut Frame, app: &mut App, area: Rect) {
    if app.mode == Mode::Scanning {
        let spinner = SPINNER[app.tick % SPINNER.len()];
        let dirs = app.scan_progress.dirs_scanned.load(Ordering::Relaxed);
        let msg = Paragraph::new(format!(
            "\n\n{spinner} Scanning developer artifacts in parallel...\n\nDirectories walked: {dirs}\nPress [q] to cancel."
        ))
        .alignment(Alignment::Center)
        .style(Style::default().fg(Color::Cyan))
        .block(Block::default().borders(Borders::ALL).title(" Artifacts "));
        f.render_widget(msg, area);
        return;
    }

    if app.filtered_indices.is_empty() {
        let msg = if app.artifacts.is_empty() {
            "\n\nNo matching developer artifacts found."
        } else {
            "\n\nNo artifacts match your current filter. Press [/] then [Esc] to clear."
        };
        let empty = Paragraph::new(msg)
            .alignment(Alignment::Center)
            .style(Style::default().fg(Color::Green))
            .block(Block::default().borders(Borders::ALL).title(" Artifacts "));
        f.render_widget(empty, area);
        return;
    }

    let header_cells = ["", "Ecosystem", "Size", "Age", "Artifact Path"]
        .iter()
        .map(|h| {
            Cell::from(*h).style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )
        });
    let header = Row::new(header_cells).height(1).bottom_margin(1);

    let root_ref: &Path = &app.root;
    let rows = app.filtered_indices.iter().map(|&idx| {
        let a = &app.artifacts[idx];
        let checked = app.selected_paths.contains(&a.path);
        let checkbox = if checked { "[x]" } else { "[ ]" };
        let check_style = if checked {
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::DarkGray)
        };

        let size_color = if a.size_bytes >= 1024 * 1024 * 1024 {
            Color::LightRed
        } else if a.size_bytes >= 200 * 1024 * 1024 {
            Color::Yellow
        } else {
            Color::White
        };

        let age_color = if a.age_days >= 30 {
            Color::Green
        } else {
            Color::Gray
        };

        let rel_path = if a.kind == ArtifactKind::GlobalCache {
            format!("[CACHE] {} — {}", a.project_name, a.path.display())
        } else {
            a.path
                .strip_prefix(root_ref)
                .unwrap_or(&a.path)
                .display()
                .to_string()
        };

        Row::new(vec![
            Cell::from(checkbox).style(check_style),
            Cell::from(a.ecosystem.label()).style(
                Style::default()
                    .fg(ecosystem_color(a.ecosystem))
                    .add_modifier(Modifier::BOLD),
            ),
            Cell::from(format!("{:>10}", format_size(a.size_bytes)))
                .style(Style::default().fg(size_color)),
            Cell::from(format!("{:>8}", format_age(a.last_modified)))
                .style(Style::default().fg(age_color)),
            Cell::from(rel_path),
        ])
    });

    let title = if app.search_query.is_empty() {
        format!(" Artifacts ({}) ", app.filtered_indices.len())
    } else {
        format!(
            " Artifacts ({}/{}) — Filter: '{}' ",
            app.filtered_indices.len(),
            app.artifacts.len(),
            app.search_query
        )
    };

    let table = Table::new(
        rows,
        [
            Constraint::Length(4),
            Constraint::Length(11),
            Constraint::Length(11),
            Constraint::Length(9),
            Constraint::Min(25),
        ],
    )
    .header(header)
    .block(Block::default().borders(Borders::ALL).title(title))
    .row_highlight_style(
        Style::default()
            .bg(Color::DarkGray)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol("> ");

    f.render_stateful_widget(table, area, &mut app.table_state);
}

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    let text = if app.mode == Mode::Search {
        Line::from(vec![
            Span::styled(" / ", Style::default().fg(Color::Black).bg(Color::Yellow)),
            Span::raw(format!(" {}_", app.search_query)),
            Span::styled(
                "   (Enter: apply | Esc: clear)",
                Style::default().fg(Color::DarkGray),
            ),
        ])
    } else if let Some(ref msg) = app.status_message {
        Line::from(vec![
            Span::styled(
                format!(" {msg} "),
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "  |  [Space] Select  [o] Old(30d+)  [a] All  [d] Delete  [/] Filter  [s] Sort  [q] Quit",
                Style::default().fg(Color::DarkGray),
            ),
        ])
    } else {
        Line::from(vec![
            Span::styled(" [↑↓/jk]", Style::default().fg(Color::Cyan)),
            Span::raw(" Move  "),
            Span::styled("[Space]", Style::default().fg(Color::Cyan)),
            Span::raw(" Select  "),
            Span::styled("[a]", Style::default().fg(Color::Cyan)),
            Span::raw(" All  "),
            Span::styled("[o]", Style::default().fg(Color::Cyan)),
            Span::raw(" Stale >=30d  "),
            Span::styled("[s]", Style::default().fg(Color::Cyan)),
            Span::raw(" Sort  "),
            Span::styled("[/]", Style::default().fg(Color::Cyan)),
            Span::raw(" Filter  "),
            Span::styled("[d]", Style::default().fg(Color::Red)),
            Span::raw(" Clean  "),
            Span::styled("[q]", Style::default().fg(Color::Cyan)),
            Span::raw(" Quit"),
        ])
    };

    let footer = Paragraph::new(text).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray)),
    );
    f.render_widget(footer, area);
}

fn draw_confirm_modal(f: &mut Frame, app: &App) {
    let (count, bytes) = app.selected_stats();
    let area = centered_rect(56, 30, f.area());
    f.render_widget(Clear, area);

    let action = match app.delete_mode {
        DeleteMode::Permanent => "PERMANENTLY DELETE",
        DeleteMode::Trash => "MOVE TO TRASH",
        DeleteMode::DryRun => "SIMULATE DELETING (DRY-RUN)",
    };

    let text = vec![
        Line::from(""),
        Line::from(Span::styled(
            format!("{action} {count} directories?"),
            Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::raw("Space to reclaim: "),
            Span::styled(
                format_size(bytes),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                " [y / Enter] Confirm ",
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Red)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("    "),
            Span::styled(
                " [n / Esc] Cancel ",
                Style::default().fg(Color::Black).bg(Color::Gray),
            ),
        ]),
    ];

    let modal = Paragraph::new(text)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .block(
            Block::default()
                .title(" Confirm Cleanup ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Red)),
        );
    f.render_widget(modal, area);
}

fn draw_deleting_modal(f: &mut Frame, app: &App) {
    let area = centered_rect(50, 24, f.area());
    f.render_widget(Clear, area);
    let spinner = SPINNER[app.tick % SPINNER.len()];
    let (done, total) = app.delete_progress;

    let modal = Paragraph::new(format!(
        "\n{spinner} Cleaning directories...\n\nProgress: {done} / {total}"
    ))
    .alignment(Alignment::Center)
    .style(Style::default().fg(Color::Yellow))
    .block(
        Block::default()
            .title(" Cleaning ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Yellow)),
    );
    f.render_widget(modal, area);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

fn ecosystem_color(eco: Ecosystem) -> Color {
    match eco {
        Ecosystem::Rust => Color::LightRed,
        Ecosystem::Node => Color::Green,
        Ecosystem::Python => Color::Yellow,
        Ecosystem::Java => Color::Red,
        Ecosystem::DotNet => Color::Magenta,
        Ecosystem::Cpp => Color::Blue,
        Ecosystem::Flutter => Color::Cyan,
        Ecosystem::Zig => Color::LightYellow,
        Ecosystem::Elixir => Color::LightMagenta,
        Ecosystem::Swift => Color::LightRed,
        Ecosystem::Terraform => Color::LightBlue,
        Ecosystem::Go => Color::Cyan,
    }
}
