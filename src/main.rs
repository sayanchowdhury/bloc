// bloc.rs

use chrono::Local;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    env,
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    process::Command,
    thread,
    time::Duration,
};
use tempfile::NamedTempFile;

const LOG_FILE: &str = "pomodoro_log.json";
const POMODORO_DURATION_25: u64 = 25 * 60; // 25 minutes
const POMODORO_DURATION_45: u64 = 45 * 60; // 45 minutes

#[derive(Serialize, Deserialize, Debug)]
struct PomodoroEntry {
    time: String,
    task: String,
    task_id: Option<String>, // Taskwarrior task ID
}

type PomodoroLog = HashMap<String, Vec<PomodoroEntry>>;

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

fn start_pomodoro() {
    println!("\nChoose Pomodoro duration:");
    println!("1. 25 minutes (traditional)");
    println!("2. 45 minutes (extended)");
    println!("3. Custom duration");

    print!("> ");
    io::stdout().flush().unwrap();

    let mut choice = String::new();
    io::stdin().read_line(&mut choice).unwrap();

    let (duration_secs, duration_mins) = match choice.trim() {
        "1" => (POMODORO_DURATION_25, 25),
        "2" => (POMODORO_DURATION_45, 45),
        "3" => {
            print!("Enter duration in minutes: ");
            io::stdout().flush().unwrap();

            let mut custom_input = String::new();
            io::stdin().read_line(&mut custom_input).unwrap();

            match custom_input.trim().parse::<u64>() {
                Ok(minutes) if minutes > 0 => (minutes * 60, minutes),
                _ => {
                    println!("Invalid duration. Using 25 minutes default.");
                    (POMODORO_DURATION_25, 25)
                }
            }
        }
        _ => {
            println!("Invalid choice. Using 25 minutes default.");
            (POMODORO_DURATION_25, 25)
        }
    };

    let start_time = Local::now();
    let end_time = start_time + chrono::Duration::minutes(duration_mins as i64);

    println!("\n🍅 Pomodoro started at {}!", start_time.format("%H:%M"));
    println!("📅 Will end at {}", end_time.format("%H:%M"));
    println!("⏱️  Focus for {} minutes...\n", duration_mins);

    // Countdown timer
    let mut remaining = duration_secs;
    while remaining > 0 {
        let mins = remaining / 60;
        let secs = remaining % 60;

        print!("\r⏱️  {:02}:{:02} remaining", mins, secs);
        io::stdout().flush().unwrap();

        thread::sleep(Duration::from_secs(1));
        remaining -= 1;
    }

    println!("\n\n⏰ Time's up!");

    log_task();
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

fn log_task() {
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
            let task_info = if let Some(ref id) = entry.task_id {
                format!(" [Task: {}]", id)
            } else {
                String::new()
            };
            println!("{}. [{}]{} {}", i + 1, entry.time, task_info, entry.task);
        }
    } else {
        println!("\nNo Pomodoros logged today.");
    }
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
        "# Format: [HH:MM] [TASK_ID] Task description (can be multi-line)"
    )
    .unwrap();
    writeln!(
        temp_file,
        "# TASK_ID is optional - leave empty for free-form entries"
    )
    .unwrap();
    writeln!(temp_file, "# Separate entries with '---' on its own line").unwrap();
    writeln!(temp_file, "# Lines starting with # will be ignored.").unwrap();
    writeln!(temp_file).unwrap();

    for (i, entry) in entries.iter().enumerate() {
        let task_id_part = if let Some(ref id) = entry.task_id {
            format!(" [{}]", id)
        } else {
            " []".to_string()
        };
        writeln!(temp_file, "[{}]{} {}", entry.time, task_id_part, entry.task).unwrap();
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

                // Check for optional task ID [ID]
                let (task_id, task_start) = if remaining.trim_start().starts_with('[') {
                    if let Some(id_end) = remaining.find(']') {
                        let id_part = &remaining[remaining.find('[').unwrap() + 1..id_end];
                        let task_id = if id_part.trim().is_empty() {
                            None
                        } else {
                            Some(id_part.trim().to_string())
                        };
                        (task_id, &remaining[id_end + 1..])
                    } else {
                        (None, remaining)
                    }
                } else {
                    (None, remaining)
                };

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
            content.push_str(&format!(
                "- **[{}]**{} {}\n",
                entry.time, task_info, entry.task
            ));
        }
    }
    fs::write("pomodoro_log.md", content).expect("Unable to write markdown file");
    println!("✅ Exported to pomodoro_log.md");
}

fn menu() {
    loop {
        println!("\n--- Pomodoro Logger ---");
        println!("1. Start Pomodoro");
        println!("2. View Today's Log");
        println!("3. Edit All Logs");
        println!("4. Export to Markdown");
        println!("5. Exit");

        print!("> ");
        io::stdout().flush().unwrap();

        let mut choice = String::new();
        io::stdin().read_line(&mut choice).unwrap();

        match choice.trim() {
            "1" => start_pomodoro(),
            "2" => view_today(),
            "3" => edit_log(),
            "4" => export_to_markdown(),
            "5" => {
                println!("Bye! Keep focusing! 🍅");
                break;
            }
            _ => println!("Invalid choice!"),
        }
    }
}

fn main() {
    menu();
}
