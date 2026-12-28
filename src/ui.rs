// =============================================================================
// File:            src/ui.rs
// Purpose:         Interactive desktop graphical user interface built with
//                  eframe/egui and egui_extras for visualizing step-by-step
//                  digit-constraint propagation and Base-10 Hensel lifting.
// Structure:       1. Application state (FactorizerApp, ActiveTab).
//                  2. Top control bar: semiprime input field, Full Run and
//                     Step-by-Step controls, preset test buttons, theme toggle,
//                     and CSV export button.
//                  3. Four executive summary KPI cards (Status, Factors, Digit
//                     Lengths, and Branches / Execution Time).
//                  4. Tabbed interactive data tables:
//                     - Tab 1: Stage-by-Stage Digit Reduction Table
//                     - Tab 2: Candidate Digit-Length (d_m, d_n) Bounds Table
//                     - Tab 3: Base-10 Hensel Lifting Column Trace Table
//                  5. Bottom inspector panel showing full details of any clicked
//                     stage row or export status message.
// Required Inputs: User-entered k-digit semiprime x (1 <= k <= 38) via GUI text
//                  input or preset buttons, processed by crate::engine.
// Final Output:    Real-time interactive desktop dashboard and optional UTF-8
//                  CSV report saved to the working directory.
// =============================================================================

use std::fs::File;
use std::io::Write;

use eframe::egui;
use egui_extras::{Column, TableBuilder};

use crate::engine::{
    factor_k_digit_semiprime, format_number_masks, format_space, format_u128_commas,
    FactorizationReport,
};

/// Active data-table tab in the central workspace.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Stages,
    LengthCases,
    HenselTrace,
}

/// Interactive egui desktop application state.
pub struct FactorizerApp {
    input_text: String,
    report: Option<FactorizationReport>,
    visible_step_limit: usize,
    selected_stage_idx: Option<usize>,
    active_tab: ActiveTab,
    dark_mode: bool,
    status_banner: String,
    error_banner: Option<String>,
}

impl FactorizerApp {
    /// Initializes application state, applies default light visuals, and runs an
    /// initial 5-digit semiprime demonstration (58,523 = 43 * 1,361).
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        let mut app = Self {
            input_text: "58523".to_string(),
            report: None,
            visible_step_limit: 0,
            selected_stage_idx: None,
            active_tab: ActiveTab::Stages,
            dark_mode: false,
            status_banner: "Ready. Enter any k-digit semiprime (up to 38 digits) and click Factorize."
                .to_string(),
            error_banner: None,
        };
        app.run_factorization(false);
        app
    }

    /// Parses the user input, invokes the mathematical engine, and updates UI tables.
    fn run_factorization(&mut self, step_mode: bool) {
        let cleaned: String = self
            .input_text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != ',' && *c != '_')
            .collect();

        if cleaned.is_empty() || !cleaned.chars().all(|c| c.is_ascii_digit()) {
            self.error_banner =
                Some("Invalid input: please enter a positive base-10 integer (digits 0-9).".to_string());
            return;
        }

        let x = match cleaned.parse::<u128>() {
            Ok(val) => val,
            Err(_) => {
                self.error_banner = Some(
                    "Input exceeds native 128-bit range (maximum supported value is 3.40 × 10^38 / 38 digits)."
                        .to_string(),
                );
                return;
            }
        };

        self.error_banner = None;
        let rep = factor_k_digit_semiprime(x);
        let stage_count = rep.stages.len();
        self.visible_step_limit = if step_mode && stage_count > 0 {
            1
        } else {
            stage_count
        };
        self.selected_stage_idx = if self.visible_step_limit > 0 {
            Some(self.visible_step_limit - 1)
        } else {
            None
        };
        self.status_banner = format!("{}  |  Method: {}", rep.status_message, rep.method_used);
        self.report = Some(rep);
    }

    /// Exports the stage-by-stage digit reduction table to a CSV file.
    fn export_stages_csv(&mut self) {
        let rep = match &self.report {
            Some(r) if !r.stages.is_empty() => r,
            _ => {
                self.error_banner = Some("Run a factorization before exporting CSV.".to_string());
                return;
            }
        };

        let filename = format!("semiprime_{}_stages.csv", rep.x);
        let write_result = (|| -> std::io::Result<()> {
            let mut file = File::create(&filename)?;
            // Write UTF-8 BOM for seamless Microsoft Excel opening.
            file.write_all(&[0xEF, 0xBB, 0xBF])?;
            writeln!(
                file,
                "Step,Mathematical Rule / Stage,Allowed Lengths (d_m d_n),m Digit Ranges,n Digit Ranges,Remaining Space,Reduction (%),Explanation"
            )?;
            for st in &rep.stages {
                writeln!(
                    file,
                    "{},\"{}\",\"{}\",\"{}\",\"{}\",{:.0},{:.6}%,\"{}\"",
                    st.step,
                    st.title.replace('"', "\"\""),
                    st.allowed_lengths.replace('"', "\"\""),
                    st.m_digit_ranges.replace('"', "\"\""),
                    st.n_digit_ranges.replace('"', "\"\""),
                    st.remaining_space,
                    st.reduction_pct,
                    st.explanation.replace('"', "\"\""),
                )?;
            }
            Ok(())
        })();

        match write_result {
            Ok(()) => {
                self.error_banner = None;
                let abs_hint = std::env::current_dir()
                    .map(|p| p.join(&filename).display().to_string())
                    .unwrap_or(filename);
                self.status_banner = format!("CSV report exported successfully to: {}", abs_hint);
            }
            Err(err) => {
                self.error_banner = Some(format!("Failed to export CSV: {}", err));
            }
        }
    }

    /// Renders a single KPI summary card inside a styled frame.
    fn render_kpi_card(&self, ui: &mut egui::Ui, label: &str, value: &str, accent: egui::Color32) {
        let (bg, border, lbl_col) = if self.dark_mode {
            (
                egui::Color32::from_rgb(30, 41, 59),
                egui::Color32::from_rgb(51, 65, 85),
                egui::Color32::from_rgb(148, 163, 184),
            )
        } else {
            (
                egui::Color32::from_rgb(255, 255, 255),
                egui::Color32::from_rgb(203, 213, 225),
                egui::Color32::from_rgb(71, 85, 105),
            )
        };

        egui::Frame::none()
            .fill(bg)
            .rounding(egui::Rounding::same(6.0))
            .inner_margin(egui::Margin::same(10.0))
            .stroke(egui::Stroke::new(1.0, border))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(egui::RichText::new(label).size(11.0).strong().color(lbl_col));
                ui.add_space(2.0);
                ui.label(egui::RichText::new(value).size(14.0).strong().color(accent));
            });
    }

    /// Renders Tab 1: Stage-by-Stage Digit Reduction Table.
    fn render_stages_table(&mut self, ui: &mut egui::Ui) {
        let stages_snapshot = match &self.report {
            Some(rep) => {
                let limit = self.visible_step_limit.min(rep.stages.len());
                rep.stages[..limit].to_vec()
            }
            None => return,
        };

        let mut clicked_row: Option<usize> = None;
        let selected = self.selected_stage_idx;

        ui.push_id("stages_table_area", |ui| {
            egui::ScrollArea::horizontal().show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .sense(egui::Sense::click())
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(48.0))
                    .column(Column::initial(220.0).at_least(150.0))
                    .column(Column::initial(135.0).at_least(100.0))
                    .column(Column::initial(260.0).at_least(170.0))
                    .column(Column::initial(260.0).at_least(170.0))
                    .column(Column::initial(125.0).at_least(95.0))
                    .column(Column::initial(125.0).at_least(110.0))
                    .column(Column::remainder().at_least(240.0))
                    .header(26.0, |mut header| {
                        header.col(|ui| { ui.strong("Step"); });
                        header.col(|ui| { ui.strong("Mathematical Rule / Stage"); });
                        header.col(|ui| { ui.strong("Allowed (d_m, d_n)"); });
                        header.col(|ui| { ui.strong("m Digit Ranges (MSD -> Units)"); });
                        header.col(|ui| { ui.strong("n Digit Ranges (MSD -> Units)"); });
                        header.col(|ui| { ui.strong("Remaining Space"); });
                        header.col(|ui| { ui.strong("Reduction"); });
                        header.col(|ui| { ui.strong("Deduction & Notes"); });
                    })
                    .body(|mut body| {
                        for (idx, st) in stages_snapshot.iter().enumerate() {
                            let is_final = (st.remaining_space - 1.0).abs() < 0.5;
                            body.row(30.0, |mut row| {
                                row.set_selected(selected == Some(idx));
                                row.col(|ui| {
                                    ui.monospace(st.step.to_string());
                                });
                                row.col(|ui| {
                                    if is_final {
                                        ui.label(
                                            egui::RichText::new(&st.title)
                                                .strong()
                                                .color(egui::Color32::from_rgb(22, 163, 74)),
                                        );
                                    } else {
                                        ui.label(&st.title);
                                    }
                                });
                                row.col(|ui| {
                                    ui.monospace(&st.allowed_lengths);
                                });
                                row.col(|ui| {
                                    ui.monospace(&st.m_digit_ranges);
                                });
                                row.col(|ui| {
                                    ui.monospace(&st.n_digit_ranges);
                                });
                                row.col(|ui| {
                                    ui.monospace(format_space(st.remaining_space));
                                });
                                row.col(|ui| {
                                    let frac = (st.reduction_pct / 100.0).clamp(0.0, 1.0) as f32;
                                    ui.add(
                                        egui::ProgressBar::new(frac)
                                            .text(format!("{:.2}%", st.reduction_pct))
                                            .desired_width(110.0),
                                    );
                                });
                                row.col(|ui| {
                                    ui.label(&st.explanation);
                                });

                                if row.response().clicked() {
                                    clicked_row = Some(idx);
                                }
                            });
                        }
                    });
            });
        });

        if let Some(idx) = clicked_row {
            self.selected_stage_idx = Some(idx);
        }
    }

    /// Renders Tab 2: Candidate Digit-Length (d_m, d_n) Bounds Table.
    fn render_cases_table(&self, ui: &mut egui::Ui) {
        let cases = match &self.report {
            Some(rep) => &rep.length_cases,
            None => return,
        };

        ui.push_id("cases_table_area", |ui| {
            egui::ScrollArea::horizontal().show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::exact(95.0))
                    .column(Column::initial(130.0).at_least(100.0))
                    .column(Column::initial(180.0).at_least(130.0))
                    .column(Column::initial(190.0).at_least(140.0))
                    .column(Column::initial(250.0).at_least(170.0))
                    .column(Column::initial(250.0).at_least(170.0))
                    .column(Column::exact(105.0))
                    .column(Column::remainder().at_least(200.0))
                    .header(26.0, |mut header| {
                        header.col(|ui| { ui.strong("(d_m, d_n)"); });
                        header.col(|ui| { ui.strong("Status"); });
                        header.col(|ui| { ui.strong("m Interval"); });
                        header.col(|ui| { ui.strong("n Interval"); });
                        header.col(|ui| { ui.strong("m Allowed Digits"); });
                        header.col(|ui| { ui.strong("n Allowed Digits"); });
                        header.col(|ui| { ui.strong("Branches"); });
                        header.col(|ui| { ui.strong("Notes"); });
                    })
                    .body(|mut body| {
                        for c in cases {
                            let status_color = if c.status.contains("Solution") {
                                egui::Color32::from_rgb(22, 163, 74)
                            } else if c.status.contains("Eliminated") {
                                egui::Color32::from_rgb(220, 38, 38)
                            } else {
                                egui::Color32::from_rgb(37, 99, 235)
                            };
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

                            body.row(28.0, |mut row| {
                                row.col(|ui| { ui.monospace(format!("({}, {})", c.dm, c.dn)); });
                                row.col(|ui| {
                                    ui.label(egui::RichText::new(&c.status).strong().color(status_color));
                                });
                                row.col(|ui| { ui.monospace(&m_int); });
                                row.col(|ui| { ui.monospace(&n_int); });
                                row.col(|ui| { ui.monospace(format_number_masks(&c.m_masks, "m")); });
                                row.col(|ui| { ui.monospace(format_number_masks(&c.n_masks, "n")); });
                                row.col(|ui| { ui.monospace(format_u128_commas(c.branches_checked as u128)); });
                                row.col(|ui| { ui.label(&c.note); });
                            });
                        }
                    });
            });
        });
    }

    /// Renders Tab 3: Base-10 Hensel Lifting Column-by-Column Trace Table.
    fn render_hensel_table(&self, ui: &mut egui::Ui) {
        let trace = match &self.report {
            Some(rep) => &rep.lifting_trace,
            None => return,
        };

        if trace.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label("No lifting trace available for this input.");
            });
            return;
        }

        ui.push_id("hensel_table_area", |ui| {
            egui::ScrollArea::horizontal().show(ui, |ui| {
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .column(Column::initial(165.0).at_least(130.0))
                    .column(Column::exact(65.0))
                    .column(Column::exact(65.0))
                    .column(Column::exact(65.0))
                    .column(Column::exact(95.0))
                    .column(Column::initial(180.0).at_least(120.0))
                    .column(Column::initial(190.0).at_least(130.0))
                    .column(Column::remainder().at_least(160.0))
                    .header(26.0, |mut header| {
                        header.col(|ui| { ui.strong("Decimal Place"); });
                        header.col(|ui| { ui.strong("x_j"); });
                        header.col(|ui| { ui.strong("m_j"); });
                        header.col(|ui| { ui.strong("n_j"); });
                        header.col(|ui| { ui.strong("Carry Out"); });
                        header.col(|ui| { ui.strong("Partial m (mod 10^(j+1))"); });
                        header.col(|ui| { ui.strong("Partial n (mod 10^(j+1))"); });
                        header.col(|ui| { ui.strong("Modular Check"); });
                    })
                    .body(|mut body| {
                        for st in trace {
                            body.row(28.0, |mut row| {
                                row.col(|ui| { ui.label(&st.place_name); });
                                row.col(|ui| { ui.monospace(st.xj.to_string()); });
                                row.col(|ui| { ui.monospace(st.mj.to_string()); });
                                row.col(|ui| { ui.monospace(st.nj.to_string()); });
                                row.col(|ui| { ui.monospace(st.carry_out.to_string()); });
                                row.col(|ui| { ui.monospace(format_u128_commas(st.partial_m)); });
                                row.col(|ui| { ui.monospace(format_u128_commas(st.partial_n)); });
                                row.col(|ui| {
                                    let col = if st.mod_check.starts_with("OK") {
                                        egui::Color32::from_rgb(22, 163, 74)
                                    } else {
                                        egui::Color32::from_rgb(220, 38, 38)
                                    };
                                    ui.label(egui::RichText::new(&st.mod_check).strong().color(col));
                                });
                            });
                        }
                    });
            });
        });
    }
}

impl eframe::App for FactorizerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // =====================================================================
        // Top Header & Controls Panel
        // =====================================================================
        egui::TopBottomPanel::top("top_controls").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Semiprime Digit-Constraint Factorizer")
                            .size(18.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new(
                            "Step-by-step digit length determination, per-place digit restriction, W_30 sieve, and Base-10 Hensel lifting (x = m × n, m <= n)",
                        )
                        .size(11.5)
                        .weak(),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let theme_lbl = if self.dark_mode { "Light Mode" } else { "Dark Mode" };
                    if ui.button(theme_lbl).clicked() {
                        self.dark_mode = !self.dark_mode;
                        ctx.set_visuals(if self.dark_mode {
                            egui::Visuals::dark()
                        } else {
                            egui::Visuals::light()
                        });
                    }
                    if ui.button("Export CSV").clicked() {
                        self.export_stages_csv();
                    }
                });
            });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            // Input bar and primary action buttons
            let mut trigger_full = false;
            let mut trigger_step = false;

            ui.horizontal(|ui| {
                ui.strong("Semiprime x:");
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.input_text)
                        .desired_width(280.0)
                        .font(egui::TextStyle::Monospace)
                        .hint_text("Enter positive integer (up to 38 digits)..."),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    trigger_full = true;
                }

                if ui.button("Factorize (Full)").clicked() {
                    trigger_full = true;
                }
                if ui.button("Start Step-by-Step").clicked() {
                    trigger_step = true;
                }

                let total_stages = self.report.as_ref().map_or(0, |r| r.stages.len());
                let can_prev = self.visible_step_limit > 1;
                let can_next = self.visible_step_limit < total_stages;

                if ui.add_enabled(can_prev, egui::Button::new("< Prev Step")).clicked() {
                    self.visible_step_limit -= 1;
                    self.selected_stage_idx = Some(self.visible_step_limit - 1);
                }
                if ui.add_enabled(can_next, egui::Button::new("Next Step >")).clicked() {
                    self.visible_step_limit += 1;
                    self.selected_stage_idx = Some(self.visible_step_limit - 1);
                }

                if total_stages > 0 {
                    ui.monospace(format!("Showing {}/{} stages", self.visible_step_limit, total_stages));
                }
            });

            if trigger_full {
                self.run_factorization(false);
            } else if trigger_step {
                self.run_factorization(true);
            }

            // Preset sample buttons
            ui.add_space(4.0);
            let mut preset_clicked: Option<&str> = None;
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Presets:").weak());
                let presets: &[(&str, &str)] = &[
                    ("5d (2×4): 58523", "58523"),
                    ("5d Hard (3×3): 97319", "97319"),
                    ("5d Square: 16129", "16129"),
                    ("5d (1×4): 35021", "35021"),
                    ("7d (4×4): 9323891", "9323891"),
                    ("12d (6×6): 100001299949", "100001299949"),
                    ("16d (8×9): 1000001970000133", "1000001970000133"),
                    ("19d (10×10): 1000000016000000063", "1000000016000000063"),
                ];
                for &(label, val) in presets {
                    if ui.small_button(label).clicked() {
                        preset_clicked = Some(val);
                    }
                }
            });

            if let Some(val) = preset_clicked {
                self.input_text = val.to_string();
                self.run_factorization(false);
            }

            if let Some(err) = &self.error_banner {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(err)
                        .strong()
                        .color(egui::Color32::from_rgb(220, 38, 38)),
                );
            }

            ui.add_space(6.0);
        });

        // =====================================================================
        // Bottom Stage Inspector Panel
        // =====================================================================
        egui::TopBottomPanel::bottom("bottom_inspector")
            .resizable(true)
            .min_height(92.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                ui.strong("Selected Stage Details & Status");
                ui.separator();

                let detail_str = if let (Some(rep), Some(idx)) = (&self.report, self.selected_stage_idx) {
                    if let Some(st) = rep.stages.get(idx) {
                        format!(
                            "[Step {} — {}]  |  Allowed Lengths: {}  |  Remaining Space: {} (Reduction: {:.4}%)\n\
                             m Digit Ranges: {}\n\
                             n Digit Ranges: {}\n\
                             Deduction: {}",
                            st.step,
                            st.title,
                            st.allowed_lengths,
                            format_space(st.remaining_space),
                            st.reduction_pct,
                            st.m_digit_ranges,
                            st.n_digit_ranges,
                            st.explanation
                        )
                    } else {
                        self.status_banner.clone()
                    }
                } else {
                    self.status_banner.clone()
                };

                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.monospace(&detail_str);
                });
                ui.add_space(4.0);
            });

        // =====================================================================
        // Central Workspace: Summary KPI Cards + Tabbed Tables
        // =====================================================================
        egui::CentralPanel::default().show(ctx, |ui| {
            // Summary KPI Cards
            if let Some(rep) = &self.report {
                let status_val = if rep.is_valid_semiprime {
                    "Valid Semiprime"
                } else {
                    "Not a Semiprime"
                };
                let status_col = if rep.is_valid_semiprime {
                    egui::Color32::from_rgb(22, 163, 74)
                } else {
                    egui::Color32::from_rgb(220, 38, 38)
                };
                let factors_val = match (rep.m, rep.n) {
                    (Some(m), Some(n)) => format!("{} × {}", format_u128_commas(m), format_u128_commas(n)),
                    _ => "Not Found".to_string(),
                };
                let lengths_val = match (rep.dm, rep.dn) {
                    (Some(dm), Some(dn)) => format!("k = {} -> ({}d, {}d)", rep.k, dm, dn),
                    _ => format!("k = {}", rep.k),
                };
                let perf_val = format!(
                    "{} branches | {:.3} ms",
                    format_u128_commas(rep.total_branches as u128),
                    rep.elapsed_ms
                );
                let primary_col = if self.dark_mode {
                    egui::Color32::from_rgb(241, 245, 249)
                } else {
                    egui::Color32::from_rgb(15, 23, 42)
                };

                ui.columns(4, |cols| {
                    self.render_kpi_card(&mut cols[0], "STATUS", status_val, status_col);
                    self.render_kpi_card(&mut cols[1], "PRIME FACTORS (m × n)", &factors_val, primary_col);
                    self.render_kpi_card(&mut cols[2], "DIGIT LENGTHS (k -> d_m, d_n)", &lengths_val, primary_col);
                    self.render_kpi_card(&mut cols[3], "BRANCHES / RUNTIME", &perf_val, primary_col);
                });
                ui.add_space(8.0);
            }

            // Tab selector bar
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::Stages,
                    "1. Stage-by-Stage Digit Reduction",
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::LengthCases,
                    "2. Digit-Length Cases (d_m, d_n) & Bounds",
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    ActiveTab::HenselTrace,
                    "3. Base-10 Hensel Lifting Trace",
                );
            });
            ui.separator();
            ui.add_space(4.0);

            // Active table content
            match self.active_tab {
                ActiveTab::Stages => self.render_stages_table(ui),
                ActiveTab::LengthCases => self.render_cases_table(ui),
                ActiveTab::HenselTrace => self.render_hensel_table(ui),
            }
        });
    }
}
