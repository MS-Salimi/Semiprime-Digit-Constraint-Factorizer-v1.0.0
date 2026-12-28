# Semiprime Digit-Constraint Factorizer (Rust + egui)
<p align="center">
  <a href="https://github.com/MS-Salimi/Semiprime-Digit-Constraint-Factorizer-v1.0.0/releases/latest">
    <img src="https://img.shields.io/github/v/release/MS-Salimi/Semiprime-Digit-Constraint-Factorizer-v1.0.0?style=flat-square&color=2563eb&label=Latest%20Release" alt="Latest Release">
  </a>
  <a href="https://github.com/MS-Salimi/Semiprime-Digit-Constraint-Factorizer-v1.0.0/releases">
    <img src="https://img.shields.io/github/downloads/MS-Salimi/Semiprime-Digit-Constraint-Factorizer-v1.0.0/total?style=flat-square&color=16a34a&label=Downloads" alt="Total Downloads">
  </a>
  <a href="https://github.com/MS-Salimi/Semiprime-Digit-Constraint-Factorizer-v1.0.0/actions/workflows/build-windows-exe.yml">
    <img src="https://github.com/MS-Salimi/Semiprime-Digit-Constraint-Factorizer-v1.0.0/actions/workflows/build-windows-exe.yml/badge.svg" alt="Build Windows EXE">
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D6?style=flat-square" alt="Windows x64">
  <img src="https://img.shields.io/badge/Built%20with-Rust%20%2B%20egui-dea584?style=flat-square&logo=rust&logoColor=white" alt="Rust + egui">
</p>

<p align="center">
  <a href="https://github.com/MS-Salimi/Semiprime-Digit-Constraint-Factorizer-v1.0.0/releases/latest/download/semiprime_digit_factorizer.exe">
    <img src="https://img.shields.io/badge/Download_Latest-semiprime__digit__factorizer.exe-16a34a?style=for-the-badge&logo=github&logoColor=white" alt="Download semiprime_digit_factorizer.exe">
  </a>
</p>

A high-performance, standalone Windows desktop application written in **Rust** using **`eframe` / `egui`** that factors any $k$-digit semiprime $x = m \times n$ ($m \le n$, up to 38 digits in native 128-bit unsigned arithmetic) through **step-by-step digit-constraint propagation** and **Base-10 Hensel lifting**.

Instead of treating factorization as a black box, the application visually demonstrates how the candidate digit lengths $(d_m, d_n)$ and the permissible digits at every decimal place value (units, tens, hundreds, thousands, etc.) are progressively narrowed down until the unique prime factors $m$ and $n$ are locked.

---

## Key Features

- **Completely Standalone Windows `.exe`**: Compiled with static CRT linkage (`+crt-static`), full Link-Time Optimization (LTO), stripped debug symbols, and a custom multi-resolution Windows icon (`assets/app_icon.ico`) embedded directly into the PE resource table. No Python runtime, Visual C++ Redistributable, or external DLLs are required on the user's machine.
- **Native 128-Bit Mathematical Engine**: Supports every $k$-digit semiprime up to $38$ digits ($x \le 3.40 \times 10^{38}$) with overflow-safe modular arithmetic, deterministic/strong Miller-Rabin primality testing, and 10-bit `u16` digit bitmasks for single-cycle pruning.
- **Interactive Stage-by-Stage Desktop Interface**: Includes a full-execution mode, an interactive **Step-by-Step** browser (`< Prev Step` / `Next Step >`), visual search-space reduction progress bars, clickable stage inspection, Light/Dark themes, built-in 5-digit to 19-digit presets, and one-click UTF-8 CSV export.
- **Automated GitHub Actions Build Pipeline**: Ready-to-run workflow (`.github/workflows/build-windows-exe.yml`) that executes the built-in Rust unit test suite and builds the signed-resource Windows `.exe` directly on GitHub servers.

---

## Repository Structure and Script Reference

Every source and configuration file includes a structured header detailing its purpose, architecture, required inputs, and final output.

| File | Purpose | Required Inputs | Final Output |
| :--- | :--- | :--- | :--- |
| `Cargo.toml` | Rust package manifest defining metadata, pinned `eframe` / `egui_extras` (`=0.29.1`) dependencies, `build.rs` hook, and release LTO profile. | Rust toolchain (`rustc`/`cargo`), `src/`, `assets/`, `build.rs`. | Guides Cargo compilation of `semiprime_digit_factorizer.exe`. |
| `.cargo/config.toml` | Configures `+crt-static` for `x86_64-pc-windows-msvc`. | Cargo targeting Windows x64 MSVC. | Eliminates runtime dependency on `vcruntime140.dll`. |
| `build.rs` | Zero-dependency Rust build script that locates Windows SDK `rc.exe` (or GNU `windres`), compiles `assets/app.rc`, and passes the binary resource to the linker. | `assets/app.rc`, `assets/app_icon.ico`, Windows SDK `rc.exe`. | Compiled `.res` resource linked into the `.exe` binary. |
| `assets/app.rc` | Windows Resource Script assigning Resource ID `1` to `app_icon.ico` and defining PE `VERSIONINFO` properties. | `assets/app_icon.ico`. | Binary icon and Windows Explorer file metadata inside `.exe`. |
| `assets/app_icon.ico` | Multi-resolution Windows icon (`16×16` through `256×256` RGBA). | Embedded at build time via `assets/app.rc`. | Desktop, Explorer, and Taskbar icon for `.exe`. |
| `assets/window_icon_64x64.rgba` | Raw `64×64` RGBA icon pixel buffer (`16,384` bytes). | Embedded via `include_bytes!` in `src/main.rs`. | Title-bar window icon rendered by `eframe` without an external image decoder crate. |
| `src/engine.rs` | Mathematical factorization core: 7-stage digit-constraint pipeline, `u128` overflow-safe arithmetic, `u16` digit-mask Hensel lifting, Fermat & Brent Pollard-Rho accelerators, and unit tests. | Unsigned 128-bit integer $x \ge 4$. | `FactorizationReport` containing $(m, n)$, $(d_m, d_n)$, stage tables, case intervals, and Hensel lifting trace. |
| `src/ui.rs` | Interactive `eframe`/`egui` GUI with KPI summary cards, three tabbed `egui_extras` tables, step-by-step controls, inspector panel, theme toggle, and CSV export. | User input $x$ and `FactorizationReport` from `src/engine.rs`. | Real-time interactive desktop dashboard and optional `.csv` report. |
| `src/main.rs` | Application entry point configuring the `eframe` viewport and embedded window icon, plus an optional `--cli` interactive terminal mode. | Runtime user input (GUI or `--cli`). | Desktop GUI window or formatted terminal tables. |
| `.github/workflows/build-windows-exe.yml` | GitHub Actions workflow automating testing and Windows x64 `.exe` compilation. | Repository push, `v*` tag, or manual workflow dispatch on GitHub. | Downloadable `.exe` build artifact (and Release asset on `v*` tags). |

---

## Mathematical Pipeline Overview

Given a $k$-digit semiprime $x = \overline{x_{k-1}\dots x_1 x_0}$ with unknown prime factors $m \le n$:

1. **Stage 0 — Unconstrained Initial Space**: Enumerates all baseline digit-length pairs satisfying $d_m + d_n \in \{k, k+1\}$ and $d_m \le d_n$.
2. **Stage 1 — Single-Digit Factor Digit Rules ($m \in \{2, 3, 5, 7\}$)**: Tests even units digit ($2$), digit sum modulo $3$ ($3$), units digit $5$ ($5$), and alternating 3-digit block sum modulo $7$ ($7$). If none hold, $\gcd(x, 210) = 1$, eliminating all $d_m = 1$ cases and restricting units digits to $\{1, 3, 7, 9\}$.
3. **Stage 2 — Perfect Square Test & Mutual Interval Tightening**: Applies digit preconditions for $m = n = \sqrt{x}$ ($x_0 \in \{1,9\}$, $S(x) \equiv 1 \pmod 3$, $x \equiv 1 \pmod 4$, $S(x) \bmod 9 \in \{1,4,7\}$). For $m < n$, iteratively tightens $[m_{\min}, m_{\max}]$ and $[n_{\min}, n_{\max}]$ against $11 \le m \le \lfloor\sqrt{x}\rfloor < n \le \lfloor x/11 \rfloor$ and exact $d$-digit prime bounds, eliminating infeasible $(d_m, d_n)$ configurations and restricting leading digits.
4. **Stage 3 — Units-Digit Pair Lock**: Reduces the $100$ raw unit-digit pairs to exactly $4$ ordered pairs satisfying $m_0 n_0 \equiv x_0 \pmod{10}$ (a 96% reduction) and applies prime tens-digit structural constraints.
5. **Stage 4 — Universal Tens-Digit Parity Law & Unique $n_1$ Lock**: Because the carry $c_1 = \lfloor m_0 n_0 / 10 \rfloor$ is always even for $m_0, n_0 \in \{1,3,7,9\}$, $(m_1 + n_1) \equiv x_1 \pmod 2$. Furthermore, $n_1 \equiv (x_1 - c_1 - m_1 n_0)\cdot m_0^{-1} \pmod{10}$ uniquely locks $n_1$ given $m_1$.
6. **Stage 5 — $W_{30}$ Digit-Sum Filter (mod 3 & 9) & Mod-7 Sieve**: Enforces $S(m) \not\equiv 0 \pmod 3$, $S(n) \not\equiv 0 \pmod 3$, $S(m)\cdot S(n) \equiv S(x) \pmod 9$, and non-divisibility by $7$.
7. **Stage 6 — Base-10 Hensel Lifting & Hybrid Accelerators**: Performs bitmask-accelerated Base-10 Hensel lifting from units ($10^0$) upward, verifying $M \cdot N \equiv x \pmod{10^{j+1}}$ at every column. For very large balanced inputs ($k \ge 15$), Fermat's method (for close factors) and Brent's Pollard-Rho algorithm seamlessly accelerate discovery before reconstructing the complete column-by-column Hensel verification trace.

---

## How to Build the Standalone `.exe` on GitHub (No Local Tools Needed)

You can compile `semiprime_digit_factorizer.exe` entirely in the cloud using GitHub Actions:

1. **Create a new GitHub repository**:
   - Sign in to [github.com](https://github.com) and click **New repository** (e.g., `semiprime-digit-factorizer`).
   - Leave it empty and click **Create repository**.
2. **Upload all project files** (preserving folder structure):
   - Extract the provided ZIP archive to a local folder.
   - **Recommended via Git** (ensures hidden folders `.cargo/` and `.github/` are uploaded cleanly):
     ```bash
     git init
     git add .
     git commit -m "Initial commit: Rust egui semiprime factorizer"
     git branch -M main
     git remote add origin https://github.com/<YOUR_USERNAME>/<YOUR_REPO>.git
     git push -u origin main
     ```
   - **Alternative via GitHub Web UI**: If uploading through the browser, verify that both `.cargo/config.toml` and `.github/workflows/build-windows-exe.yml` are present in the repository (some file pickers hide dot-folders; if needed, create `.github/workflows/build-windows-exe.yml` and `.cargo/config.toml` directly via **Add file → Create new file** on GitHub).
3. **Wait for the automatic build**:
   - Open the **Actions** tab in your GitHub repository.
   - Select the **Build Standalone Windows EXE** workflow run (or click **Run workflow** manually at any time).
   - GitHub Actions will automatically run all unit tests (`cargo test --release`) and compile the statically linked Windows executable with your custom icon.
4. **Download your `.exe`**:
   - Once the workflow completes with a green checkmark, scroll to the **Artifacts** section at the bottom of the workflow summary page.
   - Click **`semiprime_digit_factorizer-windows-x64`** to download the ZIP containing **`semiprime_digit_factorizer.exe`**.
5. **Optional — Publish a permanent GitHub Release**:
   - Push a version tag such as `git tag v1.0.0 && git push origin v1.0.0` (or create a Release tagged `v1.0.0` in the GitHub UI). The workflow automatically attaches `semiprime_digit_factorizer.exe` to the Release page.

### Building Locally on Windows (Optional)

If you have Rust and the Visual Studio C++ Build Tools installed locally:

```powershell
cargo test --release
cargo build --release --target x86_64-pc-windows-msvc
```

The standalone executable will be generated at:
`target\x86_64-pc-windows-msvc\release\semiprime_digit_factorizer.exe`

---

## Using the `.exe` Application and Interactive Interface

Double-click **`semiprime_digit_factorizer.exe`** to open the desktop application. No installation or external dependencies are required.

### Controls and Navigation
- **Semiprime `x` Input Box**: Enter any positive integer up to 38 digits (commas, underscores, and spaces are automatically ignored). Press **Enter** or click **Factorize (Full)** to run all stages immediately.
- **Step-by-Step Exploration**: Click **Start Step-by-Step** to begin at Stage 0, then use **Next Step >** and **< Prev Step** to observe how digit lengths, allowed digit sets, and the remaining search space shrink at each mathematical stage.
- **Presets Bar**: Click any built-in sample (5-digit to 19-digit semiprimes, including prime squares, single-digit factors, and balanced hard cases) to test immediately.
- **Export CSV**: Saves the complete stage-by-stage table as a UTF-8 BOM CSV file (`semiprime_<x>_stages.csv`) in the current directory for direct analysis in Microsoft Excel.
- **Dark Mode / Light Mode**: Switches the desktop color theme instantly.

### Summary KPI Cards & Tabbed Tables
- **Top KPI Cards**: Display the semiprime validation status, factored prime pair $m \times n$, digit length breakdown ($k \to d_m, d_n$), and performance telemetry (digit branches inspected and runtime in milliseconds).
- **Tab 1 — Stage-by-Stage Digit Reduction**: Displays every stage with columns for *Step*, *Mathematical Rule / Stage*, *Allowed $(d_m, d_n)$*, *$m$ Digit Ranges*, *$n$ Digit Ranges*, *Remaining Space*, visual *Reduction* progress bar, and *Deduction & Notes*. Clicking any row displays its complete unabbreviated text in the bottom **Selected Stage Details** panel.
- **Tab 2 — Digit-Length Cases $(d_m, d_n)$ & Bounds**: Lists every candidate and eliminated length pair with exact numeric intervals $[m_{\min}, m_{\max}]$ and $[n_{\min}, n_{\max}]$, allowed digit masks per decimal place, and branch counts.
- **Tab 3 — Base-10 Hensel Lifting Trace**: Displays the column-by-column decimal multiplication proof from units ($10^0$) to the most significant digit, showing $x_j$, $m_j$, $n_j$, outgoing carry, partial factors $M, N$, and modular verification `OK (mod 10^(j+1))`.

### Optional Command-Line Mode (`--cli`)

To run the same engine in a Windows terminal without opening the graphical window:

```powershell
.\semiprime_digit_factorizer.exe --cli
```
