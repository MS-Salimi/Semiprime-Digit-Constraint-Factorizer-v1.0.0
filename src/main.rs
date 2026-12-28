// =============================================================================
// File:            src/main.rs
// Purpose:         Application entry point for the k-Digit Semiprime
//                  Digit-Constraint Factorizer. Launches the native egui
//                  desktop window with an embedded application icon, or runs in
//                  interactive CLI mode when invoked with `--cli`.
// Structure:       1. Windows subsystem directive (hides console window in
//                     release GUI builds while keeping console output for tests).
//                  2. Embedded 64x64 RGBA window icon loader (zero image-crate
//                     dependency).
//                  3. Interactive CLI runner (`run_cli`) for terminal usage.
//                  4. `main()` dispatcher selecting GUI or CLI mode.
// Required Inputs: Optional CLI flag `--cli` (or GUI user input at runtime);
//                  embedded `assets/window_icon_64x64.rgba` at compile time.
// Final Output:    Launches the interactive desktop GUI window (or terminal
//                  session) displaying step-by-step digit restrictions and
//                  prime factors (m, n) for any k-digit semiprime x.
// =============================================================================

#![cfg_attr(all(not(debug_assertions), not(test)), windows_subsystem = "windows")]

mod engine;
mod ui;

use std::io::{self, Write};
use std::sync::Arc;

use eframe::egui;

use crate::engine::{
    factor_k_digit_semiprime, format_number_masks, format_space, format_u128_commas,
    FactorizationReport,
};
use crate::ui::FactorizerApp;

/// Raw 64x64 RGBA pixels compiled directly into the executable for the window icon.
const WINDOW_ICON_RGBA: &[u8] = include_bytes!("../assets/window_icon_64x64.rgba");

/// Constructs an `egui::IconData` instance from the embedded 64x64 RGBA bytes.
fn load_embedded_window_icon() -> Arc<egui::IconData> {
    Arc::new(egui::IconData {
        rgba: WINDOW_ICON_RGBA.to_vec(),
        width: 64,
        height: 64,
    })
}

/// Prints a formatted ASCII report of all stages and tables to stdout.
fn print_cli_report(rep: &FactorizationReport) {
    let sep = "=".repeat(96);
    println!("\n{}", sep);
    println!(
        "Factorization Report for x = {} ({}-digit integer)",
        format_u128_commas(rep.x),
        rep.k
    );
    println!("Status:  {}", rep.status_message);
    println!(
        "Method:  {} | Branches: {} | Elapsed: {:.3} ms",
        rep.method_used,
        format_u128_commas(rep.total_branches as u128),
        rep.elapsed_ms
    );
    println!("{}", sep);

    if !rep.stages.is_empty() {
        println!("\n--- Stage-by-Stage Digit Restriction Table ---");
        for st in &rep.stages {
            println!(
                "[Step {}] {}\n  Allowed Lengths : {}\n  m Digit Ranges  : {}\n  n Digit Ranges  : {}\n  Remaining Space : {} (Reduction: {:.4}%)\n  Deduction       : {}",
                st.step,
                st.title,
                st.allowed_lengths,
                st.m_digit_ranges,
                st.n_digit_ranges,
                format_space(st.remaining_space),
                st.reduction_pct,
                st.explanation
            );
            println!("{}", "-".repeat(96));
        }
    }

    if !rep.length_cases.is_empty() {
        println!("\n--- Candidate Digit-Length Cases (d_m, d_n) ---");
        for c in &rep.length_cases {
            let m_int = if c.m_lo > 0 {
                format!("[{}, {}]", format_u128_commas(c.m_lo), format_u128_commas(c.m_hi))
            } else {
                "—".to_string()
            };
            let n_int = if c.n_lo > 0 {
                format!("[{}, {}]", format_u128_commas(c.n_lo), format_u128_commas(c.n_hi))
            } else {
                "—".to_string()
            };
            println!(
                "  ({},{}) | {:16} | m ∈ {:20} | n ∈ {:22} | m_digits: {} | branches: {}",
                c.dm,
                c.dn,
                c.status,
                m_int,
                n_int,
                format_number_masks(&c.m_masks, "m"),
                c.branches_checked
            );
        }
    }

    if !rep.lifting_trace.is_empty() {
        println!("\n--- Base-10 Hensel Lifting Trace ---");
        for st in &rep.lifting_trace {
            println!(
                "  {:24} | x_j={} | m_j={} | n_j={} | carry={:2} | M={} | N={} | {}",
                st.place_name,
                st.xj,
                st.mj,
                st.nj,
                st.carry_out,
                format_u128_commas(st.partial_m),
                format_u128_commas(st.partial_n),
                st.mod_check
            );
        }
    }
}

/// Interactive terminal fallback mode (`--cli`).
fn run_cli() {
    println!("Semiprime Digit-Constraint Factorizer — Interactive CLI Mode");
    println!("Enter a positive k-digit semiprime (up to 38 digits), or type 'q' to quit.");

    let stdin = io::stdin();
    let mut line = String::new();
    loop {
        print!("\nEnter semiprime x: ");
        let _ = io::stdout().flush();
        line.clear();
        if stdin.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("q")
            || trimmed.eq_ignore_ascii_case("quit")
            || trimmed.eq_ignore_ascii_case("exit")
        {
            break;
        }
        let cleaned: String = trimmed
            .chars()
            .filter(|c| !c.is_whitespace() && *c != ',' && *c != '_')
            .collect();
        match cleaned.parse::<u128>() {
            Ok(x) => {
                let rep = factor_k_digit_semiprime(x);
                print_cli_report(&rep);
            }
            Err(_) => {
                println!("Error: please enter a valid positive integer up to 38 digits.");
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    if std::env::args().any(|arg| arg == "--cli") {
        run_cli();
        return Ok(());
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Semiprime Digit-Constraint Factorizer")
            .with_inner_size([1260.0, 780.0])
            .with_min_inner_size([980.0, 620.0])
            .with_icon(load_embedded_window_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Semiprime Digit-Constraint Factorizer",
        native_options,
        Box::new(|cc| Ok(Box::new(FactorizerApp::new(cc)))),
    )
}
