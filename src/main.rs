// bloc.rs

use chrono::Local;
use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    style::Print,
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    env,
    fs::{self, OpenOptions},
    io::{self, Read, Stdout, Write},
    process::Command,
    thread,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

const LOG_FILE: &str = "pomodoro_log.json";
const POMODORO_DURATION_25: u64 = 25 * 60; // 25 minutes
const POMODORO_DURATION_45: u64 = 45 * 60; // 45 minutes
const BIG_DIGITS: [[&str; 5]; 10] = [
    ["  ___  ", " / _ \\ ", "| | | |", "| |_| |", " \\___/ "],
    [" __ ", "/_ |", " | |", " | |", " |_|"],
    [" ___  ", "|__ \\ ", "   ) |", "  / / ", " /_/  "],
    [" ____  ", "|___ \\ ", "  __) |", " |__ < ", "|____/ "],
    [" _  _   ", "| || |  ", "| || |_ ", "|__   _|", "   |_|  "],
    [" _____ ", "| ____|", "| |__  ", "|___ \\ ", "|____/ "],
    ["  __   ", " / /_  ", "| '_ \\ ", "| (_) |", " \\___/ "],
    [" ______", "|____  |", "    / / ", "   / /  ", "  /_/   "],
    ["  ___  ", " ( _ ) ", " / _ \\ ", "| (_) |", " \\___/ "],
    ["  ___  ", " / _ \\ ", "| (_) |", " \\__, |", "   /_/ "],
];
const BIG_COLON: [&str; 5] = ["   ", " _ ", "(_)", " _ ", "(_)"];
const BIG_SPACE: [&str; 5] = ["   ", "   ", "   ", "   ", "   "];

#[derive(Serialize, Deserialize, Debug)]
struct PomodoroEntry {
    time: String,
    task: String,
    task_id: Option<String>, // Taskwarrior task ID
    duration_mins: Option<u64>,
}

type PomodoroLog = HashMap<String, Vec<PomodoroEntry>>;

struct TerminalSession;

impl TerminalSession {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let mut stdout = io::stdout();
        if let Err(err) = execute!(stdout, EnterAlternateScreen, cursor::Hide) {
            let _ = terminal::disable_raw_mode();
            return Err(err);
        }
        Ok(Self)
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
        let mut stdout = io::stdout();
        let _ = execute!(stdout, LeaveAlternateScreen, cursor::Show);
    }
}

#[derive(Clone, Copy)]
enum MainMenuAction {
    StartPomodoro,
    ViewToday,
    EditLogs,
    ExportMarkdown,
    Exit,
}

fn load_logs() -> PomodoroLog {
    if let Ok(data) = fs::read_to_string(LOG_FILE) {
        serde_json::from_str(&data).unwrap_or_default()
    } else {
        HashMap::new()
    }
}

fn save_logs(logs: &PomodoroLog) {
    let json = serde_json::to_string_pretty(logs).unwrap();
    fs::write(LOG_FILE, json).expect("Unable to write log file");
}

fn annotate_task(task_id: &str, annotation: &str) {
    let timestamp = Local::now().format("%Y-%m-%d %H:%M").to_string();
    let full_annotation = format!("🍅 Pomodoro {}: \n{}", timestamp, annotation);

    let result = Command::new("task")
        .args(&[task_id, "annotate", &full_annotation])
        .output();

    match result {
        Ok(output) if output.status.success() => {
            println!("✅ Annotation added to task {}", task_id);
        }
        Ok(output) => {
            println!(
                "⚠️  Failed to annotate task: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Err(e) => {
            println!("⚠️  Error running taskwarrior: {}", e);
        }
    }
}

fn interactive_main_menu() -> io::Result<MainMenuAction> {
    let _session = TerminalSession::enter()?;
    let mut stdout = io::stdout();
    let options = [
        ("Start Pomodoro", MainMenuAction::StartPomodoro),
        ("View Today's Log", MainMenuAction::ViewToday),
        ("Edit All Logs", MainMenuAction::EditLogs),
        ("Export to Markdown", MainMenuAction::ExportMarkdown),
        ("Exit", MainMenuAction::Exit),
    ];
    let mut selected = 0usize;

    loop {
        render_main_menu(&mut stdout, &options, selected)?;

        if event::poll(Duration::from_millis(200))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                match key.code {
                    KeyCode::Up => {
                        if selected == 0 {
                            selected = options.len() - 1;
                        } else {
                            selected -= 1;
                        }
                    }
                    KeyCode::Down => {
                        selected = (selected + 1) % options.len();
                    }
                    KeyCode::Enter => return Ok(options[selected].1),
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => {
                        return Ok(MainMenuAction::Exit);
                    }
                    _ => {}
                }
            }
        }
    }
}

fn render_main_menu(
    stdout: &mut Stdout,
    options: &[(&str, MainMenuAction)],
    selected: usize,
) -> io::Result<()> {
    let (cols, rows) = terminal::size()?;
    execute!(stdout, cursor::MoveTo(0, 0), Clear(ClearType::All))?;

    let title = "🍅 Pomodoro Logger";
    let subtitle = "Use ↑/↓ to move • Enter to select • q to quit";
    let option_width = options
        .iter()
        .map(|(label, _)| label.len() + 2)
        .max()
        .unwrap_or(0);
    let mut block_width = title.len().max(subtitle.len()).max(option_width);
    if block_width == 0 {
        block_width = 1;
    }
    let anchor_x = cols.saturating_sub(block_width as u16) / 2;
    let title_y = rows / 4;
    execute!(stdout, cursor::MoveTo(anchor_x, title_y), Print(title))?;
    execute!(
        stdout,
        cursor::MoveTo(anchor_x, title_y.saturating_add(2)),
        Print(subtitle)
    )?;

    let mut start_row = rows / 2;
    start_row = start_row.saturating_sub(options.len() as u16 / 2);

    for (index, (label, _)) in options.iter().enumerate() {
        let indicator = if index == selected { "▶" } else { " " };
        let line = format!("{} {}", indicator, label);
        execute!(
            stdout,
            cursor::MoveTo(anchor_x, start_row.saturating_add(index as u16)),
            Print(line)
        )?;
    }

    stdout.flush()
}

fn select_duration_interactive() -> io::Result<Option<(u64, u64)>> {
    let _session = TerminalSession::enter()?;
    let mut stdout = io::stdout();
    let options = vec![
        ("25 minutes (traditional)", Some((POMODORO_DURATION_25, 25))),
        ("45 minutes (extended)", Some((POMODORO_DURATION_45, 45))),
        ("Custom duration", None),
    ];
    let mut selected = 0usize;
    let mut status: Option<String> = None;

    loop {
        render_duration_menu(&mut stdout, &options, selected, status.as_deref())?;
        status = None;

        if event::poll(Duration::from_millis(200))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                match key.code {
                    KeyCode::Up => {
                        if selected == 0 {
                            selected = options.len() - 1;
                        } else {
                            selected -= 1;
                        }
                    }
                    KeyCode::Down => {
                        selected = (selected + 1) % options.len();
                    }
                    KeyCode::Esc => return Ok(None),
                    KeyCode::Enter => {
                        if let Some(duration) = options[selected].1 {
                            return Ok(Some(duration));
                        } else {
                            match prompt_custom_duration(&mut stdout)? {
                                Some(minutes) => return Ok(Some((minutes * 60, minutes))),
                                None => {
                                    status = Some("Custom duration canceled.".to_string());
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn render_duration_menu(
    stdout: &mut Stdout,
    options: &[(&str, Option<(u64, u64)>)],
    selected: usize,
    status: Option<&str>,
) -> io::Result<()> {
    let (cols, rows) = terminal::size()?;
    execute!(stdout, cursor::MoveTo(0, 0), Clear(ClearType::All))?;

    let title = "Select Pomodoro duration";
    let instruction = "Use ↑/↓ to move • Enter to confirm • Esc to cancel";
    let option_width = options
        .iter()
        .map(|(label, _)| label.len() + 2)
        .max()
        .unwrap_or(0);
    let mut block_width = title.len().max(instruction.len()).max(option_width);
    if let Some(message) = status {
        block_width = block_width.max(message.len());
    }
    if block_width == 0 {
        block_width = 1;
    }
    let anchor_x = cols.saturating_sub(block_width as u16) / 2;

    let title_y = rows / 4;
    execute!(stdout, cursor::MoveTo(anchor_x, title_y), Print(title))?;
    let instruction_y = title_y.saturating_add(2);
    execute!(
        stdout,
        cursor::MoveTo(anchor_x, instruction_y),
        Print(instruction)
    )?;

    let mut start_row = rows / 2;
    start_row = start_row.saturating_sub(options.len() as u16 / 2);

    for (index, (label, _)) in options.iter().enumerate() {
        let prefix = if index == selected { "> " } else { "  " };
        let line = format!("{}{}", prefix, label);
        let y = start_row + index as u16;
        execute!(stdout, cursor::MoveTo(anchor_x, y), Print(line))?;
    }

    if let Some(message) = status {
        execute!(
            stdout,
            cursor::MoveTo(anchor_x, rows.saturating_sub(2)),
            Print(message)
        )?;
    }

    stdout.flush()
}

fn prompt_custom_duration(stdout: &mut Stdout) -> io::Result<Option<u64>> {
    let mut input = String::new();
    let mut error: Option<String> = None;

    loop {
        render_custom_prompt(stdout, &input, error.as_deref())?;

        if event::poll(Duration::from_millis(200))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                match key.code {
                    KeyCode::Esc => return Ok(None),
                    KeyCode::Backspace => {
                        input.pop();
                    }
                    KeyCode::Enter => match input.trim().parse::<u64>() {
                        Ok(value) if value > 0 => return Ok(Some(value)),
                        _ => {
                            error = Some("Enter a positive number.".to_string());
                        }
                    },
                    KeyCode::Char(c) if c.is_ascii_digit() && input.len() < 4 => {
                        input.push(c);
                    }
                    _ => {}
                }
            }
        }
    }
}

fn render_custom_prompt(stdout: &mut Stdout, input: &str, error: Option<&str>) -> io::Result<()> {
    let (cols, rows) = terminal::size()?;
    execute!(stdout, cursor::MoveTo(0, 0), Clear(ClearType::All))?;

    let lines = vec![
        "Enter custom duration (minutes)".to_string(),
        format!("> {}", input),
        "Press Enter to confirm or Esc to go back".to_string(),
    ];
    let mut block_width = lines.iter().map(|line| line.len()).max().unwrap_or(1);
    if let Some(err) = error {
        block_width = block_width.max(err.len());
    }
    let start_row = rows.saturating_sub(lines.len() as u16) / 2;
    let anchor_x = cols.saturating_sub(block_width as u16) / 2;

    for (index, line) in lines.iter().enumerate() {
        let y = start_row.saturating_add(index as u16);
        execute!(stdout, cursor::MoveTo(anchor_x, y), Print(line))?;
    }

    if let Some(err) = error {
        execute!(
            stdout,
            cursor::MoveTo(
                anchor_x,
                start_row
                    .saturating_add(lines.len() as u16)
                    .saturating_add(1)
            ),
            Print(err)
        )?;
    }

    stdout.flush()
}

fn run_timer_ui(duration_secs: u64, duration_mins: u64) -> io::Result<bool> {
    let _session = TerminalSession::enter()?;
    let mut stdout = io::stdout();
    let start_time = Local::now();
    let end_time = start_time + chrono::Duration::seconds(duration_secs as i64);

    for remaining in (0..=duration_secs).rev() {
        render_timer_screen(
            &mut stdout,
            remaining,
            duration_secs,
            duration_mins,
            &start_time,
            &end_time,
        )?;
        if remaining == 0 {
            break;
        }

        let tick_start = Instant::now();
        while tick_start.elapsed() < Duration::from_secs(1) {
            let sleep_slice = Duration::from_millis(50);
            if event::poll(sleep_slice)? {
                if let Event::Key(key) = event::read()? {
                    if key.kind != KeyEventKind::Press {
                        continue;
                    }
                    match key.code {
                        KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Esc => {
                            return Ok(false);
                        }
                        _ => {}
                    }
                }
            } else {
                let remaining_wait = Duration::from_secs(1)
                    .checked_sub(tick_start.elapsed())
                    .unwrap_or_default();
                let sleep_for = remaining_wait.min(sleep_slice);
                if sleep_for.is_zero() {
                    break;
                }
                thread::sleep(sleep_for);
            }
        }
    }

    render_timer_completion(&mut stdout)?;
    wait_for_enter()?;
    Ok(true)
}

fn render_timer_screen(
    stdout: &mut Stdout,
    remaining_secs: u64,
    total_secs: u64,
    duration_mins: u64,
    start_time: &chrono::DateTime<Local>,
    end_time: &chrono::DateTime<Local>,
) -> io::Result<()> {
    let (cols, rows) = terminal::size()?;
    execute!(stdout, cursor::MoveTo(0, 0), Clear(ClearType::All))?;

    let header = format!(
        "Focus for {} minutes • Started {} • Ends {}",
        duration_mins,
        start_time.format("%H:%M"),
        end_time.format("%H:%M")
    );
    let header_x = cols.saturating_sub(header.len() as u16) / 2;
    execute!(stdout, cursor::MoveTo(header_x, 1), Print(header))?;

    let mins = remaining_secs / 60;
    let secs = remaining_secs % 60;
    let timer_lines = build_big_timer_lines(&format!("{:02}:{:02}", mins, secs));
    let timer_height = timer_lines.len() as u16;
    let timer_top = rows.saturating_sub(timer_height) / 2;
    for (index, line) in timer_lines.iter().enumerate() {
        let x = cols.saturating_sub(line.len() as u16) / 2;
        execute!(
            stdout,
            cursor::MoveTo(x, timer_top.saturating_add(index as u16)),
            Print(line)
        )?;
    }

    let subtitle = format!("Remaining {:02}:{:02} • Press 'q' to cancel", mins, secs);
    let subtitle_x = cols.saturating_sub(subtitle.len() as u16) / 2;
    let subtitle_y = rows.saturating_sub(2);
    execute!(
        stdout,
        cursor::MoveTo(subtitle_x, subtitle_y),
        Print(subtitle)
    )?;

    let progress = format!(
        "{:>3} / {:>3} minutes complete",
        (total_secs - remaining_secs) / 60,
        total_secs / 60
    );
    let progress_x = cols.saturating_sub(progress.len() as u16) / 2;
    let progress_y = subtitle_y.saturating_sub(2);
    execute!(
        stdout,
        cursor::MoveTo(progress_x, progress_y),
        Print(progress)
    )?;

    stdout.flush()
}

fn render_timer_completion(stdout: &mut Stdout) -> io::Result<()> {
    let (cols, rows) = terminal::size()?;
    execute!(stdout, cursor::MoveTo(0, 0), Clear(ClearType::All))?;

    let message = "⏰ Time's up!";
    let info = "Press Enter to continue";
    let prompt = "Great job staying focused.";

    let lines = [message, prompt, info];
    let mut start_row = rows / 2;
    start_row = start_row.saturating_sub(lines.len() as u16 / 2);
    for (index, line) in lines.iter().enumerate() {
        let x = cols.saturating_sub(line.len() as u16) / 2;
        execute!(
            stdout,
            cursor::MoveTo(x, start_row.saturating_add(index as u16)),
            Print(*line)
        )?;
    }

    stdout.flush()
}

fn wait_for_enter() -> io::Result<()> {
    loop {
        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            match key.code {
                KeyCode::Enter | KeyCode::Char(' ') => break,
                _ => {}
            }
        }
    }
    Ok(())
}

fn build_big_timer_lines(value: &str) -> Vec<String> {
    let mut lines = vec![String::new(); 5];
    for ch in value.chars() {
        let glyph = match ch {
            '0'..='9' => &BIG_DIGITS[(ch as u8 - b'0') as usize],
            ':' => &BIG_COLON,
            _ => &BIG_SPACE,
        };
        for (target, glyph_line) in lines.iter_mut().zip(glyph.iter()) {
            if !target.is_empty() {
                target.push(' ');
            }
            target.push_str(glyph_line);
        }
    }
    lines
}

fn start_pomodoro() {
    println!();
    match select_duration_interactive() {
        Ok(Some((duration_secs, duration_mins))) => {
            match run_timer_ui(duration_secs, duration_mins) {
                Ok(true) => {
                    println!("\n🍅 Pomodoro complete! Time to log your work.");
                    log_task(Some(duration_mins));
                }
                Ok(false) => println!("\nPomodoro canceled."),
                Err(err) => println!("⚠️  Failed to start timer: {}", err),
            }
        }
        Ok(None) => println!("Pomodoro selection canceled."),
        Err(err) => println!("⚠️  Unable to open interactive menu: {}", err),
    }
}

fn log_last_slot() {
    println!();
    match select_duration_interactive() {
        Ok(Some((_duration_secs, duration_mins))) => {
            println!("\n📝 Logging a completed {}-minute slot.", duration_mins);
            log_task(Some(duration_mins));
        }
        Ok(None) => println!("Log-last canceled."),
        Err(err) => println!("⚠️  Unable to open duration menu: {}", err),
    }
}

fn wait_for_menu_return() {
    println!("\nPress Enter to return to the menu...");
    io::stdout().flush().ok();
    let mut buffer = String::new();
    let _ = io::stdin().read_line(&mut buffer);
}

fn extract_task_references_with_content(text: &str) -> Vec<(String, String)> {
    let mut task_entries: Vec<(String, String)> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i].trim();

        // Look for lines starting with "- " that contain task references
        if line.starts_with("- ") {
            let after_dash = &line[2..].trim_start();
            let mut task_id = None;

            // Check for [123] pattern
            if after_dash.starts_with('[') {
                if let Some(end_bracket) = after_dash.find(']') {
                    let id_part = &after_dash[1..end_bracket];
                    if id_part.chars().all(|c| c.is_ascii_digit()) && !id_part.is_empty() {
                        task_id = Some(id_part.to_string());
                    }
                }
            }
            // Check for task:123 pattern
            else if after_dash.starts_with("task:") {
                let after_colon = &after_dash[5..];
                if let Some(space_pos) = after_colon.find(' ') {
                    let id_part = &after_colon[..space_pos];
                    if id_part.chars().all(|c| c.is_ascii_digit()) && !id_part.is_empty() {
                        task_id = Some(id_part.to_string());
                    }
                } else if after_colon.chars().all(|c| c.is_ascii_digit()) && !after_colon.is_empty()
                {
                    task_id = Some(after_colon.to_string());
                }
            }
            // Check for #123 pattern
            else if after_dash.starts_with('#') {
                let after_hash = &after_dash[1..];
                if let Some(space_pos) = after_hash.find(' ') {
                    let id_part = &after_hash[..space_pos];
                    if id_part.chars().all(|c| c.is_ascii_digit()) && !id_part.is_empty() {
                        task_id = Some(id_part.to_string());
                    }
                } else if after_hash.chars().all(|c| c.is_ascii_digit()) && !after_hash.is_empty() {
                    task_id = Some(after_hash.to_string());
                }
            }

            if let Some(id) = task_id {
                // Collect this task's content (the line itself + any sub-bullets)
                let mut task_content = vec![line];
                i += 1;

                // Collect sub-bullets (lines starting with whitespace + *)
                while i < lines.len() {
                    let next_line = lines[i];
                    let trimmed_next = next_line.trim();

                    // Stop if we hit another main bullet point or empty line
                    if trimmed_next.starts_with("- ") || next_line.trim().is_empty() {
                        break;
                    }

                    // Include sub-bullets and indented content
                    if next_line.starts_with("  ") || next_line.starts_with("\t") {
                        task_content.push(next_line);
                        i += 1;
                    } else {
                        break;
                    }
                }

                let content = task_content.join("\n");

                // Check if we already have this task ID, if so append content
                if let Some(existing) = task_entries
                    .iter_mut()
                    .find(|(existing_id, _)| existing_id == &id)
                {
                    existing.1.push_str("\n\n");
                    existing.1.push_str(&content);
                } else {
                    task_entries.push((id, content));
                }
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }

    task_entries
}

fn log_task(duration_mins: Option<u64>) {
    let mut logs = load_logs();
    let date_str = Local::now().format("%Y-%m-%d").to_string();

    let editor = env::var("EDITOR").unwrap_or_else(|_| "nvim".to_string());
    let mut temp_file = NamedTempFile::new().expect("Failed to create temp file");

    writeln!(temp_file, "# Write what you worked on below.").unwrap();
    writeln!(
        temp_file,
        "# To link to Taskwarrior tasks, use bullet points with task IDs:"
    )
    .unwrap();
    writeln!(temp_file, "#   - [123] task description").unwrap();
    writeln!(temp_file, "#   - task:456 another task description").unwrap();
    writeln!(temp_file, "#   - #789 yet another task").unwrap();
    writeln!(temp_file, "# Lines starting with # will be ignored.").unwrap();
    writeln!(temp_file).unwrap();

    temp_file.flush().unwrap();

    Command::new(&editor)
        .arg(temp_file.path())
        .status()
        .expect("Failed to open editor");

    let mut file = OpenOptions::new()
        .read(true)
        .open(temp_file.path())
        .expect("Failed to reopen temp file");

    let mut content = String::new();
    file.read_to_string(&mut content).unwrap();

    let task: String = content
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string();

    if task.is_empty() {
        println!("❌ No task entered. Skipping log.");
        return;
    }

    // Extract task references with their specific content
    let task_entries = extract_task_references_with_content(&task);

    // Annotate each task with only its relevant content
    for (task_id, task_content) in &task_entries {
        annotate_task(task_id, task_content);
    }

    if !task_entries.is_empty() {
        let task_ids: Vec<String> = task_entries.iter().map(|(id, _)| id.clone()).collect();
        println!(
            "📝 Annotated {} task(s): {}",
            task_entries.len(),
            task_ids.join(", ")
        );
    }

    let entry = PomodoroEntry {
        time: Local::now().format("%H:%M").to_string(),
        task,
        task_id: if task_entries.len() == 1 {
            Some(task_entries[0].0.clone())
        } else if task_entries.len() > 1 {
            let task_ids: Vec<String> = task_entries.iter().map(|(id, _)| id.clone()).collect();
            Some(format!("multiple: {}", task_ids.join(",")))
        } else {
            None
        },
        duration_mins,
    };

    logs.entry(date_str).or_insert_with(Vec::new).push(entry);

    save_logs(&logs);
    println!("✅ Task logged!");
}

fn view_today() {
    let logs = load_logs();
    let date_str = Local::now().format("%Y-%m-%d").to_string();

    if let Some(entries) = logs.get(&date_str) {
        println!("\n📜 Pomodoros for {}:", date_str);
        for (i, entry) in entries.iter().enumerate() {
            let duration_info = entry
                .duration_mins
                .map(|mins| format!(" [{}m]", mins))
                .unwrap_or_default();
            let task_info = if let Some(ref id) = entry.task_id {
                format!(" [Task: {}]", id)
            } else {
                String::new()
            };
            println!(
                "{}. [{}]{}{} {}",
                i + 1,
                entry.time,
                duration_info,
                task_info,
                entry.task
            );
        }
    } else {
        println!("\nNo Pomodoros logged today.");
    }
}

fn parse_duration_token(token: &str) -> Option<u64> {
    let trimmed = token.trim();
    let minutes_part = trimmed.strip_suffix('m')?;
    if minutes_part.is_empty() || !minutes_part.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    minutes_part.parse::<u64>().ok()
}

fn parse_bracket_token(input: &str) -> Option<(String, &str)> {
    let trimmed = input.trim_start();
    if !trimmed.starts_with('[') {
        return None;
    }
    let end = trimmed.find(']')?;
    let token = trimmed[1..end].to_string();
    let rest = &trimmed[end + 1..];
    Some((token, rest))
}

fn edit_log() {
    let mut logs = load_logs();

    if logs.is_empty() {
        println!("No logs found.");
        return;
    }

    // Show available dates
    println!("\nAvailable dates:");
    let mut dates: Vec<_> = logs.keys().collect();
    dates.sort();

    for (i, date) in dates.iter().enumerate() {
        let entry_count = logs[*date].len();
        println!("{}. {} ({} entries)", i + 1, date, entry_count);
    }

    print!("\nSelect a date to edit (number): ");
    io::stdout().flush().unwrap();

    let mut choice = String::new();
    io::stdin().read_line(&mut choice).unwrap();

    let choice_num: usize = match choice.trim().parse::<usize>() {
        Ok(num) if num > 0 && num <= dates.len() => num - 1,
        _ => {
            println!("Invalid selection.");
            return;
        }
    };

    let selected_date = dates[choice_num].clone();
    let entries = logs.get(&selected_date).unwrap();

    // Create temp file with selected date's entries
    let editor = env::var("EDITOR").unwrap_or_else(|_| "vim".to_string());
    let mut temp_file = NamedTempFile::new().expect("Failed to create temp file");

    writeln!(temp_file, "# Editing log for: {}", selected_date).unwrap();
    writeln!(
        temp_file,
        "# Format: [HH:MM] [DURATIONm] [TASK_ID] Task description (can be multi-line)"
    )
    .unwrap();
    writeln!(
        temp_file,
        "# DURATIONm and TASK_ID are optional - leave TASK_ID empty for free-form entries"
    )
    .unwrap();
    writeln!(temp_file, "# Separate entries with '---' on its own line").unwrap();
    writeln!(temp_file, "# Lines starting with # will be ignored.").unwrap();
    writeln!(temp_file).unwrap();

    for (i, entry) in entries.iter().enumerate() {
        let duration_part = entry
            .duration_mins
            .map(|mins| format!(" [{}m]", mins))
            .unwrap_or_default();
        let task_id_part = if let Some(ref id) = entry.task_id {
            format!(" [{}]", id)
        } else {
            " []".to_string()
        };
        writeln!(
            temp_file,
            "[{}]{}{} {}",
            entry.time, duration_part, task_id_part, entry.task
        )
        .unwrap();
        if i < entries.len() - 1 {
            writeln!(temp_file, "---").unwrap();
        }
    }
    temp_file.flush().unwrap();

    // Open editor
    Command::new(&editor)
        .arg(temp_file.path())
        .status()
        .expect("Failed to open editor");

    // Read back the edited content
    let mut file = OpenOptions::new()
        .read(true)
        .open(temp_file.path())
        .expect("Failed to reopen temp file");

    let mut content = String::new();
    file.read_to_string(&mut content).unwrap();

    // Parse the edited entries
    let mut new_entries = Vec::new();
    let content_lines: Vec<&str> = content.lines().collect();
    let mut i = 0;

    while i < content_lines.len() {
        let line = content_lines[i].trim();

        // Skip empty lines and comments
        if line.is_empty() || line.starts_with('#') {
            i += 1;
            continue;
        }

        // Look for entry starting with [HH:MM]
        if let Some(time_end) = line.find(']') {
            if line.starts_with('[') && time_end > 1 {
                let time_part = &line[1..time_end];
                let remaining = &line[time_end + 1..];

                let mut duration_mins = None;
                let mut task_id = None;
                let mut task_start = remaining;

                if let Some((token, rest)) = parse_bracket_token(task_start) {
                    if let Some(mins) = parse_duration_token(&token) {
                        duration_mins = Some(mins);
                        task_start = rest;
                        if let Some((id_token, rest_after)) = parse_bracket_token(task_start) {
                            task_id = if id_token.trim().is_empty() {
                                None
                            } else {
                                Some(id_token.trim().to_string())
                            };
                            task_start = rest_after;
                        }
                    } else {
                        task_id = if token.trim().is_empty() {
                            None
                        } else {
                            Some(token.trim().to_string())
                        };
                        task_start = rest;
                    }
                }

                let first_line_task = task_start.trim();

                // Collect all lines for this entry until we hit "---" or end of file
                let mut task_lines = vec![first_line_task];
                i += 1;

                while i < content_lines.len() {
                    let next_line = content_lines[i].trim();

                    // Stop if we hit a separator or a new entry
                    if next_line == "---" {
                        i += 1; // Skip the separator
                        break;
                    }

                    // Stop if we hit a new entry (starts with [)
                    if next_line.starts_with('[') && next_line.contains(']') {
                        break;
                    }

                    // Skip comments but include everything else
                    if !next_line.starts_with('#') {
                        task_lines.push(next_line);
                    }
                    i += 1;
                }

                let task = task_lines.join("\n").trim().to_string();

                if !task.is_empty() {
                    new_entries.push(PomodoroEntry {
                        time: time_part.to_string(),
                        task,
                        task_id,
                        duration_mins,
                    });
                }
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }

    // Update the logs
    if new_entries.is_empty() {
        // Remove the date entirely if no entries
        logs.remove(&selected_date);
        println!("🗑️  Removed all entries for {}.", selected_date);
    } else {
        logs.insert(selected_date.clone(), new_entries);
        println!(
            "✅ Updated {} entries for {}.",
            logs[&selected_date].len(),
            selected_date
        );
    }

    save_logs(&logs);
}

fn export_to_markdown() {
    let logs = load_logs();
    let mut content = String::new();
    for (date, entries) in logs {
        content.push_str(&format!("\n## {}\n", date));
        for entry in entries {
            let task_info = if let Some(ref id) = entry.task_id {
                format!(" (Task: {})", id)
            } else {
                String::new()
            };
            let duration_info = entry
                .duration_mins
                .map(|mins| format!(" ({}m)", mins))
                .unwrap_or_default();
            content.push_str(&format!(
                "- **[{}]**{}{} {}\n",
                entry.time, duration_info, task_info, entry.task
            ));
        }
    }
    fs::write("pomodoro_log.md", content).expect("Unable to write markdown file");
    println!("✅ Exported to pomodoro_log.md");
}

fn menu() {
    loop {
        let selection = match interactive_main_menu() {
            Ok(action) => action,
            Err(err) => {
                println!("⚠️  Unable to open menu: {}", err);
                break;
            }
        };

        match selection {
            MainMenuAction::StartPomodoro => {
                start_pomodoro();
                wait_for_menu_return();
            }
            MainMenuAction::ViewToday => {
                view_today();
                wait_for_menu_return();
            }
            MainMenuAction::EditLogs => {
                edit_log();
                wait_for_menu_return();
            }
            MainMenuAction::ExportMarkdown => {
                export_to_markdown();
                wait_for_menu_return();
            }
            MainMenuAction::Exit => {
                println!("Bye! Keep focusing! 🍅");
                break;
            }
        }
    }
}

fn main() {
    let mut args = env::args().skip(1);
    if let Some(command) = args.next() {
        match command.as_str() {
            "log-last" => {
                log_last_slot();
                return;
            }
            _ => {
                eprintln!("Unknown command: {}", command);
                eprintln!("Usage: bloc log-last");
                return;
            }
        }
    }
    menu();
}
