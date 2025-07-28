// pomolog.rs

use chrono::{Local};
use serde::{Serialize, Deserialize};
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
const POMODORO_DURATION: u64 = 45 * 60; // 45 minutes

#[derive(Serialize, Deserialize, Debug)]
struct PomodoroEntry {
    time: String,
    task: String,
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

fn start_pomodoro() {
    println!("\n🍅 Pomodoro started! Focus for 45 minutes...");
    thread::sleep(Duration::from_secs(POMODORO_DURATION));
    println!("\n⏰ Time's up!");

    log_task();
}

fn log_task() {
    let mut logs = load_logs();
    let date_str = Local::now().format("%Y-%m-%d").to_string();

    let editor = env::var("EDITOR").unwrap_or_else(|_| "vim".to_string());
    let mut temp_file = NamedTempFile::new().expect("Failed to create temp file");
    writeln!(temp_file, "# Write what you worked on below.\n# Lines starting with # will be ignored.").unwrap();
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

    let entry = PomodoroEntry {
        time: Local::now().format("%H:%M").to_string(),
        task,
    };

    logs.entry(date_str)
        .or_insert_with(Vec::new)
        .push(entry);

    save_logs(&logs);
    println!("✅ Task logged!");
}

fn view_today() {
    let logs = load_logs();
    let date_str = Local::now().format("%Y-%m-%d").to_string();

    if let Some(entries) = logs.get(&date_str) {
        println!("\n📜 Pomodoros for {}:", date_str);
        for (i, entry) in entries.iter().enumerate() {
            println!("{}. [{}] {}", i + 1, entry.time, entry.task);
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
    writeln!(temp_file, "# Format: [HH:MM] Task description (can be multi-line)").unwrap();
    writeln!(temp_file, "# Separate entries with '---' on its own line").unwrap();
    writeln!(temp_file, "# Lines starting with # will be ignored.").unwrap();
    writeln!(temp_file).unwrap();

    for (i, entry) in entries.iter().enumerate() {
        writeln!(temp_file, "[{}] {}", entry.time, entry.task).unwrap();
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
        if let Some(bracket_end) = line.find(']') {
            if line.starts_with('[') && bracket_end > 1 {
                let time_part = &line[1..bracket_end];
                let first_line_task = line[bracket_end + 1..].trim();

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
        println!("✅ Updated {} entries for {}.", logs[&selected_date].len(), selected_date);
    }

    save_logs(&logs);
}

fn export_to_markdown() {
    let logs = load_logs();
    let mut content = String::new();
    for (date, entries) in logs {
        content.push_str(&format!("\n## {}\n", date));
        for entry in entries {
            content.push_str(&format!("- **[{}]** {}\n", entry.time, entry.task));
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
