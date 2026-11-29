use anyhow::{ bail, Result, Context };
use clap::{Args, Parser, Subcommand, ValueEnum};
use time::{Date, macros::format_description, OffsetDateTime};
use std::fmt;
use std::str::FromStr;
use training::{ file_writer, paths, entries };
use colored::{Color, Colorize};
use std::collections::BTreeMap;

const BAR_WIDTH: usize = 30;

#[derive(Parser, Debug)]
#[command(version, about = "Food/calorie logger", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Log food. Leave empty for interactive input
    Add(AddArgs),

    /// See what you logged today so far
    Today,

    /// See what you logged this week so far
    Week,

    /// Prints calories within a certain range
    Range {
        #[arg(short = 'f', long, value_parser = parse_date)]
        from: Date,

        /// Uses today as the "to" date if blank
        #[arg(short = 't', long, value_parser = parse_date)]
        to: Option<Date>,
    }
}

#[derive(Args, Debug)]
#[group(multiple = true)]
struct AddArgs {
    #[arg(short = 't', long, requires_all = ["kcal", "meal_name"])]
    meal_type: Option<MealType>,

    #[arg(short = 'k', long, requires_all = ["meal_type", "meal_name"])]
    kcal: Option<i32>,

    #[arg(short = 'n', long, requires_all = ["meal_type", "kcal"])]
    meal_name: Option<String>,

    #[arg(short = 'd', long, requires_all = ["meal_type", "kcal", "meal_name"])]
    details: Option<String>
}

#[derive(ValueEnum, Clone, Debug)]
enum MealType {
    Breakfast,
    Lunch,
    Dinner,
    Snack
}

struct FoodEntry {
    date: Date,
    meal_type: MealType,
    kcal: i32,
    meal_name: String,
    details: Option<String>
}


impl FoodEntry {
    pub fn to_markdown(&self) -> String {
        file_writer::format_entry(
            &self.date,
            &self.meal_type,
            &self.meal_name,
            Some(self.kcal),
            self.details.as_deref()
        )
    }
}

impl FromStr for FoodEntry {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {

        let mut lines = s.lines();
        let header = lines.next().context("empty entry")?.strip_prefix("## ").context("expected header starting with '## '")?;

        let parts: Vec<&str> = header.split(" · ").map(str::trim).collect();
        if parts.len() != 3 {
            bail!("Expected three headers but got {}: {:?}", parts.len(), parts);
        }

        let date = entries::parse_header_date(parts[0])?;
        let meal_type = parts[1].parse::<MealType>().with_context(|| format!("invalid meal type '{}'", parts[1]))?;
        let kcal: i32 = parts[2].strip_suffix(" kcal").with_context(|| format!("expected <N> kcal, but got '{}'", parts[2]))?.parse().with_context(|| format!("parsing kcal from '{}'", parts[2]))?;
        let meal_name = lines.by_ref().find(|l| !l.trim().is_empty()).context("missing meal name")?.trim().to_string();
        let details = entries::extract_details_from_log_file(lines);

        Ok(FoodEntry { date, meal_type, meal_name, kcal, details })
    }
}

impl entries::HasDate for FoodEntry {
    fn date(&self) -> Date { self.date }
}

impl fmt::Display for MealType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MealType::Breakfast => { write!(f, "breakfast") }
            MealType::Lunch => { write!(f, "lunch") }
            MealType::Dinner => { write!(f, "dinner") }
            MealType::Snack => { write!(f, "snack") }
        }
    }
}

impl FromStr for MealType {
  type Err = ParseMealTypeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
           "breakfast" | "b" => Ok(MealType::Breakfast),
            "lunch" | "l" => Ok(MealType::Lunch),
            "dinner" | "d" => Ok(MealType::Dinner),
            "snack" | "s" => Ok(MealType::Snack),
              _ => Err(ParseMealTypeError),
        }
    }
}


#[derive(Debug)]
pub struct ParseMealTypeError;

impl fmt::Display for ParseMealTypeError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "valid options: breakfast, lunch, dinner, snack")
  }
}

impl std::error::Error for ParseMealTypeError {}

fn parse_date(s: &str) -> Result<Date, time::error::Parse> {
    let format = format_description!("[year]-[month]-[day]");
    Date::parse(s, &format)
}

// if `date` is none or greater than today, it returns today
fn clamp_to_today(date: Option<Date>) -> Date {
      let today = today();
      date.map_or(today, |d| d.min(today))
}

pub fn today() -> Date {
  OffsetDateTime::now_local()
    .unwrap_or_else(|_| OffsetDateTime::now_utc())
    .date()
}


fn main() -> Result<()> {
    match Cli::parse().command {
        Commands::Add(args) => {
            let entry = FoodEntry {
                date: OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc()).date(),
                meal_type: file_writer::resolve(args.meal_type, "Enter the meal type (b, l, d, s)")?,
                kcal: file_writer::resolve(args.kcal, "Enter number of kcal")?,
                meal_name: file_writer::resolve(args.meal_name, "Enter the name of meal")?,
                details: args.details.or_else(|| file_writer::parse_stdin("Enter any details/notes on the meal", false)),
            };
            file_writer::add_log_entry(&paths::food_log_path(), &entry.to_markdown())?;
            Ok(())
        }
        Commands::Today => {
            println!("Summary for today");
            Ok(())
        }
        Commands::Week => {
            println!("Summary for this week starting from Monday 00:00 PT to today");
            Ok(())
        }
        Commands::Range { from, to } => {
            let range = entries::DateRange::new(from, clamp_to_today(to))?;
            let entries: Vec<FoodEntry> = entries::entries_in_range(&paths::food_log_path(), &range)?;
            println!("{}", format_food_range(&entries, range));
            Ok(())
        }
    }
}

fn meal_color(meal: &MealType) -> Color {
  match meal {
    MealType::Breakfast => Color::Yellow,
    MealType::Lunch => Color::Green,
    MealType::Dinner => Color::Blue,
    MealType::Snack => Color::Magenta,
  }
}

fn format_food_range(food_entries: &[FoodEntry], range: entries::DateRange) -> String {
    if food_entries.is_empty() {
        return "No entries in this range".dimmed().to_string();
    }
    
    let mut by_day: BTreeMap<Date, Vec<&FoodEntry>> = BTreeMap::new();
    for entry in food_entries {
        by_day.entry(entry.date).or_default().push(entry); 
    }

    let name_width = food_entries.iter().map(|e| e.meal_name.chars().count()).max().unwrap_or(0);
    let mut lines: Vec<String> = Vec::new();
    let mut grand_total = 0;

    for (date, day) in &by_day {
        let day_total: i32 = day.iter().map(|e| e.kcal).sum();
        grand_total += day_total;
        lines.push(format!("{}  {}", format!("{} {date}", date.weekday()).bold().cyan(), format!("{day_total} kcal").bold()));

        for e in day {
            let meal = format!("{:<9}", e.meal_type.to_string()).color(meal_color(&e.meal_type)).bold();
            lines.push(format!("  {meal} {:<name_width$}  {:>5} kcal", e.meal_name, e.kcal));
            if let Some(details) = &e.details {
                lines.push(format!("    {}", details.dimmed().italic()));
            }
        }
        lines.push(String::new());
    }

 // Averages
  let logged_days = by_day.len() as i32;
  let avg_logged = grand_total / logged_days;
  let avg_calendar = grand_total / range.days() as i32;

  lines.push(format!(
    "{} {}",
    "Total".bold(),
    format!("{grand_total} kcal").bold().green(),
  ));
  lines.push(format!(
    "{} {}  {}",
    "Average".bold(),
    format!("{avg_logged} kcal/day").bold().green(),
    format!("over {logged_days} logged days").dimmed(),
  ));
  lines.push(format!(
    "{} {}  {}",
    "Average".bold(),
    format!("{avg_calendar} kcal/day").bold().green(),
    format!("over {} calendar days", range.days()).dimmed(),
  ));

  // Bar chart
  let max_total = by_day
    .values()
    .map(|day| day.iter().map(|e| e.kcal).sum::<i32>())
    .max()
    .unwrap_or(1)
    .max(1);

  lines.push(String::new());
  lines.push(
    format!(
      "{} {} {} {}",
      "Legend:".dimmed(),
      "Breakfast".yellow(),
      "Lunch".green(),
      format!("{} {}", "Dinner".blue(), "Snack".magenta()),
    ),
  );

  for (date, day) in &by_day {
    let day_total: i32 = day.iter().map(|e| e.kcal).sum();

    // One colored segment per entry, in the order they were logged.
    let bar: String = day
      .iter()
      .map(|e| {
        let len = (e.kcal as f64 * BAR_WIDTH as f64 / max_total as f64).round() as usize;
        "█".repeat(len).color(meal_color(&e.meal_type)).to_string()
      })
      .collect();

    lines.push(format!("{date} {bar} {day_total}"));
  }

  lines.join("\n")

}
