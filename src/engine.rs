// =============================================================================
// File:            src/engine.rs
// Purpose:         Core mathematical engine for factoring arbitrary k-digit
//                  semiprimes (x = m * n, m <= n, up to 38 digits in native u128)
//                  via step-by-step digit-constraint propagation and Base-10
//                  Hensel lifting.
// Structure:       1. Mathematical constants (mod-10 inverses, unit-digit pairs,
//                     2-digit prime tens filters, and 10-bit digit masks).
//                  2. Data structures for full step-by-step reporting
//                     (StageRecord, LengthCaseInfo, LiftingStep, FactorizationReport).
//                  3. Overflow-safe 128-bit number-theoretic primitives
//                     (isqrt_u128, add_mod, mul_mod, pow_mod, Miller-Rabin).
//                  4. Digit-range interval extraction and formatting utilities.
//                  5. Base-10 Hensel lifting solver using u16 bitmasks plus
//                     Fermat and Brent Pollard-Rho accelerators for large k.
//                  6. Main 7-stage pipeline (factor_k_digit_semiprime) and
//                     built-in unit test suite.
// Required Inputs: An unsigned 128-bit integer x >= 4 (any k-digit semiprime
//                  with 1 <= k <= 38, or up to u128::MAX).
// Final Output:    A FactorizationReport struct containing prime factors (m, n),
//                  digit lengths (d_m, d_n), stage-by-stage digit restriction
//                  records, per-case interval bounds, Hensel lifting trace, and
//                  performance telemetry.
// =============================================================================

use std::collections::BTreeMap;
use std::time::Instant;

// =============================================================================
// Base-10 Mathematical Constants
// =============================================================================

/// Multiplicative inverse modulo 10 for digits coprime to 10: {1, 3, 7, 9}.
#[inline]
fn inv_mod10(d: u8) -> u8 {
    match d {
        1 => 1,
        3 => 7,
        7 => 3,
        9 => 9,
        _ => 0,
    }
}

/// Returns the exact 4 valid unit-digit pairs (m0, n0) satisfying m0 * n0 == x0 (mod 10).
fn unit_pairs_for(x0: u8) -> &'static [(u8, u8)] {
    match x0 {
        1 => &[(1, 1), (3, 7), (7, 3), (9, 9)],
        3 => &[(1, 3), (3, 1), (7, 9), (9, 7)],
        7 => &[(1, 7), (7, 1), (3, 9), (9, 3)],
        9 => &[(1, 9), (9, 1), (3, 3), (7, 7)],
        _ => &[],
    }
}

/// Allowed tens digits (m1) for 2-digit primes grouped by units digit (mod-3 & mod-7 pruned).
fn allowed_m1_2digit(m0: u8) -> &'static [u8] {
    match m0 {
        1 => &[1, 3, 4, 6, 7],    // 11, 31, 41, 61, 71
        3 => &[1, 2, 4, 5, 7, 8], // 13, 23, 43, 53, 73, 83
        7 => &[1, 3, 4, 6, 9],    // 17, 37, 47, 67, 97
        9 => &[1, 2, 5, 7, 8],    // 19, 29, 59, 79, 89
        _ => &[],
    }
}

/// Bitmask for units digits coprime to 10: {1, 3, 7, 9}.
const COPRIME10_MASK: u16 = (1 << 1) | (1 << 3) | (1 << 7) | (1 << 9);

// =============================================================================
// Public Report Data Structures
// =============================================================================

/// Represents a single stage in the interactive stage-by-stage reduction table.
#[derive(Clone, Debug)]
pub struct StageRecord {
    pub step: usize,
    pub title: String,
    pub allowed_lengths: String,
    pub m_digit_ranges: String,
    pub n_digit_ranges: String,
    pub remaining_space: f64,
    pub reduction_pct: f64,
    pub explanation: String,
}

/// Represents a candidate or eliminated digit-length combination (d_m, d_n).
#[derive(Clone, Debug)]
pub struct LengthCaseInfo {
    pub dm: usize,
    pub dn: usize,
    pub status: String, // "Allowed" | "Eliminated" | "Solution Found"
    pub m_lo: u128,
    pub m_hi: u128,
    pub n_lo: u128,
    pub n_hi: u128,
    /// Per-place allowed digit bitmasks (index 0 = units, index d-1 = MSD).
    pub m_masks: Vec<u16>,
    pub n_masks: Vec<u16>,
    pub branches_checked: u64,
    pub note: String,
}

/// Represents one decimal place in the Base-10 Hensel lifting verification trace.
#[derive(Clone, Debug)]
pub struct LiftingStep {
    pub pos: usize,
    pub place_name: String,
    pub xj: u8,
    pub mj: u8,
    pub nj: u8,
    pub carry_out: u64,
    pub partial_m: u128,
    pub partial_n: u128,
    pub mod_check: String,
}

/// Complete output of the factorization pipeline.
#[derive(Clone, Debug)]
pub struct FactorizationReport {
    pub x: u128,
    pub k: usize,
    pub is_valid_semiprime: bool,
    pub status_message: String,
    pub m: Option<u128>,
    pub n: Option<u128>,
    pub dm: Option<usize>,
    pub dn: Option<usize>,
    pub method_used: String,
    pub elapsed_ms: f64,
    pub total_branches: u64,
    pub initial_space: f64,
    pub stages: Vec<StageRecord>,
    pub length_cases: Vec<LengthCaseInfo>,
    pub lifting_trace: Vec<LiftingStep>,
}

// =============================================================================
// Overflow-Safe 128-Bit Number-Theoretic Primitives
// =============================================================================

/// Exact integer square root for u128 using Newton-Raphson iteration.
pub fn isqrt_u128(n: u128) -> u128 {
    if n < 2 {
        return n;
    }
    let bit_len = 128 - n.leading_zeros();
    let shift = (bit_len + 1) / 2;
    let mut x = if shift >= 128 { u128::MAX } else { 1u128 << shift };
    loop {
        let y = (x + n / x) >> 1;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Overflow-free modular addition: (a + b) mod m.
#[inline]
fn add_mod(a: u128, b: u128, m: u128) -> u128 {
    let a = a % m;
    let b = b % m;
    if a >= m - b {
        a - (m - b)
    } else {
        a + b
    }
}

/// Overflow-free modular multiplication: (a * b) mod m for full 128-bit integers.
#[inline]
fn mul_mod(mut a: u128, mut b: u128, m: u128) -> u128 {
    if m <= 1 {
        return 0;
    }
    a %= m;
    b %= m;
    if let Some(prod) = a.checked_mul(b) {
        return prod % m;
    }
    let mut res: u128 = 0;
    while b > 0 {
        if (b & 1) == 1 {
            res = add_mod(res, a, m);
        }
        a = add_mod(a, a, m);
        b >>= 1;
    }
    res
}

/// Overflow-free modular exponentiation: (base^exp) mod m.
fn pow_mod(mut base: u128, mut exp: u128, m: u128) -> u128 {
    if m <= 1 {
        return 0;
    }
    let mut result: u128 = 1;
    base %= m;
    while exp > 0 {
        if (exp & 1) == 1 {
            result = mul_mod(result, base, m);
        }
        base = mul_mod(base, base, m);
        exp >>= 1;
    }
    result
}

/// Binary Euclidean greatest common divisor.
fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// Miller-Rabin primality test (deterministic for all 64-bit integers and
/// 25-base strong pseudoprime test for 65..128-bit integers).
pub fn is_prime(n: u128) -> bool {
    if n < 2 {
        return false;
    }
    const SMALL_PRIMES: [u128; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
    for &p in &SMALL_PRIMES {
        if n == p {
            return true;
        }
        if n % p == 0 {
            return false;
        }
    }

    let mut d = n - 1;
    let mut s: u32 = 0;
    while (d & 1) == 0 {
        d >>= 1;
        s += 1;
    }

    const LARGE_BASES: [u128; 25] = [
        2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83,
        89, 97,
    ];
    let bases: &[u128] = if n <= u64::MAX as u128 {
        &SMALL_PRIMES
    } else {
        &LARGE_BASES
    };

    for &a in bases {
        if a >= n {
            break;
        }
        let mut x = pow_mod(a, d, n);
        if x == 1 || x == n - 1 {
            continue;
        }
        let mut composite = true;
        for _ in 0..(s - 1) {
            x = mul_mod(x, x, n);
            if x == n - 1 {
                composite = false;
                break;
            }
        }
        if composite {
            return false;
        }
    }
    true
}

/// Smallest prime greater than or equal to n (returns None on u128 overflow).
fn next_prime_ge(mut n: u128) -> Option<u128> {
    if n <= 2 {
        return Some(2);
    }
    if (n & 1) == 0 {
        n = n.checked_add(1)?;
    }
    while !is_prime(n) {
        n = n.checked_add(2)?;
    }
    Some(n)
}

/// Largest prime less than or equal to n (returns 0 if n < 2).
fn prev_prime_le(mut n: u128) -> u128 {
    if n < 2 {
        return 0;
    }
    if n == 2 {
        return 2;
    }
    if (n & 1) == 0 {
        n -= 1;
    }
    while n >= 3 && !is_prime(n) {
        n -= 2;
    }
    if n >= 2 { n } else { 0 }
}

/// Returns (smallest d-digit prime, largest d-digit prime) clamped to u128::MAX.
fn prime_bounds_for_digits(d: usize) -> Option<(u128, u128)> {
    if d == 0 || d > 39 {
        return None;
    }
    if d == 1 {
        return Some((2, 7));
    }
    let lo_raw = 10u128.checked_pow((d - 1) as u32)?;
    let hi_raw = match 10u128.checked_pow(d as u32) {
        Some(v) => v - 1,
        None => u128::MAX,
    };
    let p_lo = next_prime_ge(lo_raw)?;
    let p_hi = prev_prime_le(hi_raw);
    if p_lo <= p_hi {
        Some((p_lo, p_hi))
    } else {
        None
    }
}

#[inline]
fn ceil_div(a: u128, b: u128) -> u128 {
    if b == 0 {
        return u128::MAX;
    }
    let q = a / b;
    let r = a % b;
    if r == 0 { q } else { q.saturating_add(1) }
}

/// Number of base-10 digits of a positive integer.
pub fn count_digits(mut n: u128) -> usize {
    if n == 0 {
        return 1;
    }
    let mut c = 0;
    while n > 0 {
        c += 1;
        n /= 10;
    }
    c
}

/// Sum of decimal digits of n.
fn digit_sum(mut n: u128) -> u64 {
    let mut s = 0u64;
    while n > 0 {
        s += (n % 10) as u64;
        n /= 10;
    }
    s
}

/// Digit-based divisibility test for 7 (alternating sum of 3-digit blocks).
fn divisible_by_7_digit_rule(mut n: u128) -> bool {
    let mut alt_sum: i64 = 0;
    let mut sign: i64 = 1;
    while n > 0 {
        alt_sum += sign * ((n % 1000) as i64);
        n /= 1000;
        sign = -sign;
    }
    (alt_sum % 7) == 0
}

// =============================================================================
// Digit-Mask Extraction & Formatting Utilities
// =============================================================================

/// Extracts per-place allowed digit bitmasks (index 0 = units, index d-1 = MSD)
/// for all exact `num_digits`-digit integers in [lo, hi].
pub fn digit_masks_from_interval(lo: u128, hi: u128, num_digits: usize) -> Vec<u16> {
    if lo > hi || num_digits == 0 {
        return vec![0u16; num_digits.max(1)];
    }
    let s_lo = format!("{:0width$}", lo, width = num_digits);
    let s_hi = format!("{:0width$}", hi, width = num_digits);
    let b_lo = s_lo.as_bytes();
    let b_hi = s_hi.as_bytes();

    let mut masks_msd_first = Vec::with_capacity(num_digits);
    let mut same_prefix = true;

    for i in 0..num_digits {
        let d_lo = b_lo[i] - b'0';
        let d_hi = b_hi[i] - b'0';
        if same_prefix {
            if d_lo == d_hi {
                masks_msd_first.push(1u16 << d_lo);
            } else {
                let mut m = 0u16;
                for d in d_lo..=d_hi {
                    m |= 1u16 << d;
                }
                masks_msd_first.push(m);
                same_prefix = false;
            }
        } else {
            masks_msd_first.push(0x03FF); // All digits 0..=9
        }
    }

    masks_msd_first.reverse();
    masks_msd_first
}

/// Converts a 10-bit digit bitmask into a compact mathematical set string.
pub fn format_digit_mask(mask: u16) -> String {
    let mut digits: Vec<u8> = Vec::with_capacity(10);
    for d in 0..10u8 {
        if (mask & (1u16 << d)) != 0 {
            digits.push(d);
        }
    }
    if digits.is_empty() {
        return "∅".to_string();
    }
    if digits.len() == 1 {
        return format!("{{{}}}", digits[0]);
    }
    let is_contiguous = digits
        .windows(2)
        .all(|w| w[1] == w[0] + 1);
    if is_contiguous && digits.len() >= 4 {
        return format!("{{{}..{}}}", digits[0], digits[digits.len() - 1]);
    }
    let joined = digits
        .iter()
        .map(|d| d.to_string())
        .collect::<Vec<_>>()
        .join(",");
    format!("{{{}}}", joined)
}

/// Formats per-place allowed digit bitmasks from MSD down to units (pos 0).
pub fn format_number_masks(masks_units_first: &[u16], var_name: &str) -> String {
    if masks_units_first.is_empty() {
        return "—".to_string();
    }
    let mut parts = Vec::with_capacity(masks_units_first.len());
    for pos in (0..masks_units_first.len()).rev() {
        parts.push(format!("{}{} ∈ {}", var_name, pos, format_digit_mask(masks_units_first[pos])));
    }
    parts.join(" | ")
}

/// Aggregates allowed digit masks across all surviving (d_m, d_n) cases.
fn format_aggregated_cases(cases: &[LengthCaseInfo], for_m: bool) -> String {
    let mut grouped: BTreeMap<usize, Vec<u16>> = BTreeMap::new();
    for c in cases {
        if c.status == "Eliminated" {
            continue;
        }
        let masks = if for_m { &c.m_masks } else { &c.n_masks };
        let d = masks.len();
        if d == 0 {
            continue;
        }
        let entry = grouped.entry(d).or_insert_with(|| vec![0u16; d]);
        for (pos, &mask) in masks.iter().enumerate() {
            entry[pos] |= mask;
        }
    }
    if grouped.is_empty() {
        return "—".to_string();
    }
    let var_name = if for_m { "m" } else { "n" };
    grouped
        .iter()
        .map(|(d, masks)| format!("[{}d]: {}", d, format_number_masks(masks, var_name)))
        .collect::<Vec<_>>()
        .join("  ||  ")
}

/// Formats an integer with thousands separators (e.g., 58,523).
pub fn format_u128_commas(n: u128) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

/// Formats floating-point search-space magnitudes cleanly (commas or scientific notation).
pub fn format_space(val: f64) -> String {
    if !val.is_finite() || val < 0.0 {
        return "—".to_string();
    }
    if val < 1e12 {
        format_u128_commas(val.round() as u128)
    } else {
        let exp = val.log10().floor() as i32;
        let mant = val / 10f64.powi(exp);
        format!("{:.2} × 10^{}", mant, exp)
    }
}

fn calc_reduction(initial: f64, current: f64) -> f64 {
    if initial <= 0.0 || current >= initial {
        0.0
    } else {
        100.0 * (1.0 - (current / initial))
    }
}

fn place_value_name(pos: usize) -> String {
    match pos {
        0 => "Units (10^0)".to_string(),
        1 => "Tens (10^1)".to_string(),
        2 => "Hundreds (10^2)".to_string(),
        3 => "Thousands (10^3)".to_string(),
        4 => "Ten-Thousands (10^4)".to_string(),
        5 => "Hundred-Thousands (10^5)".to_string(),
        6 => "Millions (10^6)".to_string(),
        _ => format!("Place 10^{}", pos),
    }
}

// =============================================================================
// Accelerators for Very Large Semiprimes (Fermat + Brent Pollard-Rho)
// =============================================================================

/// Fast Fermat factorization probe for factors close to sqrt(x).
fn fermat_factor_fast(x: u128, max_steps: usize) -> Option<(u128, u128)> {
    if (x & 1) == 0 {
        return Some((2, x / 2));
    }
    let mut a = isqrt_u128(x);
    if a.checked_mul(a).map_or(false, |sq| sq < x) {
        a = a.checked_add(1)?;
    }
    for _ in 0..max_steps {
        let a2 = a.checked_mul(a)?;
        let b2 = a2 - x;
        let b = isqrt_u128(b2);
        if b * b == b2 {
            let m = a - b;
            let n = a + b;
            if m > 1 {
                return Some(if m <= n { (m, n) } else { (n, m) });
            }
        }
        a = a.checked_add(1)?;
    }
    None
}

/// Deterministic SplitMix64 PRNG (zero external crate dependency).
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_u128_in_range(&mut self, upper: u128) -> u128 {
        if upper <= 1 {
            return 1;
        }
        let hi = self.next_u64() as u128;
        let lo = self.next_u64() as u128;
        let val = (hi << 64) | lo;
        1 + (val % (upper - 1))
    }
}

/// Brent's cycle-detection variant of Pollard's Rho algorithm in overflow-free u128.
fn pollard_rho_brent(n: u128) -> u128 {
    if (n & 1) == 0 {
        return 2;
    }
    if n % 3 == 0 {
        return 3;
    }
    let mut rng = SplitMix64(0x2026_1228_CAFE_BABE);
    loop {
        let mut y = rng.next_u128_in_range(n);
        let c = rng.next_u128_in_range(n);
        let m_step: usize = 128;
        let mut g: u128 = 1;
        let mut r: usize = 1;
        let mut q: u128 = 1;
        let mut x_val = y;
        let mut ys = y;

        while g == 1 {
            x_val = y;
            for _ in 0..r {
                y = add_mod(mul_mod(y, y, n), c, n);
            }
            let mut k_step: usize = 0;
            while k_step < r && g == 1 {
                ys = y;
                let limit = m_step.min(r - k_step);
                for _ in 0..limit {
                    y = add_mod(mul_mod(y, y, n), c, n);
                    let diff = if x_val >= y { x_val - y } else { y - x_val };
                    q = mul_mod(q, diff, n);
                }
                g = gcd_u128(q, n);
                k_step += limit;
            }
            r <<= 1;
        }

        if g == n {
            loop {
                ys = add_mod(mul_mod(ys, ys, n), c, n);
                let diff = if x_val >= ys { x_val - ys } else { ys - x_val };
                g = gcd_u128(diff, n);
                if g > 1 {
                    break;
                }
            }
        }

        if g < n {
            return g;
        }
    }
}

// =============================================================================
// Hensel Lifting Verification Trace Builder
// =============================================================================

/// Reconstructs the exact column-by-column Base-10 Hensel lifting trace for (m, n).
fn build_hensel_trace(x: u128, m: u128, n: u128) -> Vec<LiftingStep> {
    let k = count_digits(x);
    let dm = count_digits(m);
    let dn = count_digits(n);
    let steps_count = k.max(dn);

    let mut x_digits = vec![0u8; steps_count];
    let mut m_digits = vec![0u8; steps_count];
    let mut n_digits = vec![0u8; steps_count];

    let mut tx = x;
    let mut tm = m;
    let mut tn = n;
    for j in 0..steps_count {
        x_digits[j] = (tx % 10) as u8;
        m_digits[j] = (tm % 10) as u8;
        n_digits[j] = (tn % 10) as u8;
        tx /= 10;
        tm /= 10;
        tn /= 10;
    }

    let mut trace = Vec::with_capacity(steps_count);
    let mut partial_m: u128 = 0;
    let mut partial_n: u128 = 0;
    let mut carry_in: u64 = 0;

    for j in 0..steps_count {
        let pow10 = 10u128.checked_pow(j as u32);
        let xj = x_digits[j];
        let mj = if j < dm { m_digits[j] } else { 0 };
        let nj = if j < dn { n_digits[j] } else { 0 };

        if let Some(p10) = pow10 {
            partial_m = partial_m.saturating_add((mj as u128).saturating_mul(p10));
            partial_n = partial_n.saturating_add((nj as u128).saturating_mul(p10));
        }

        let mut col_sum: u64 = carry_in;
        for a in 0..=j {
            col_sum += (m_digits[a] as u64) * (n_digits[j - a] as u64);
        }
        let carry_out = col_sum / 10;
        carry_in = carry_out;

        let ok = match 10u128.checked_pow((j + 1) as u32) {
            Some(modulus) => mul_mod(partial_m, partial_n, modulus) == (x % modulus),
            None => partial_m.checked_mul(partial_n) == Some(x),
        };

        trace.push(LiftingStep {
            pos: j,
            place_name: place_value_name(j),
            xj,
            mj,
            nj,
            carry_out,
            partial_m,
            partial_n,
            mod_check: if ok {
                format!("OK (mod 10^{})", j + 1)
            } else {
                "Mismatch".to_string()
            },
        });
    }
    trace
}

// =============================================================================
// Core Base-10 Hensel Lifting Solver with u16 Bitmasks
// =============================================================================

struct HenselContext<'a> {
    x: u128,
    dm: usize,
    dn: usize,
    m_lo: u128,
    m_hi: u128,
    n_lo: u128,
    n_hi: u128,
    m_masks: &'a [u16],
    n_masks: &'a [u16],
    pow10: Vec<u128>,
    sx_mod9: u64,
    max_branches: u64,
    branches: u64,
    hit_limit: bool,
}

impl<'a> HenselContext<'a> {
    /// Computes d = ((x - m_part * n_part) mod 10^(j+1)) / 10^j safely without underflow.
    #[inline]
    fn base_diff_digit(&self, j: usize, m_part: u128, n_part: u128) -> i32 {
        let p10 = self.pow10[j];
        let p10_next = self.pow10[j + 1];
        let prod_mod = mul_mod(m_part, n_part, p10_next);
        let x_mod = self.x % p10_next;
        let rem_mod = if x_mod >= prod_mod { x_mod - prod_mod } else { p10_next - (prod_mod - x_mod) };
        (rem_mod / p10) as i32
    }

    /// Lifts the remaining upper digits of n (from start_pos to dn-1) once m_cand is fixed.
    fn lift_remaining_n(&self, m_cand: u128, mut n_cand: u128, inv_m0: i32, start_pos: usize) -> Option<u128> {
        for t in start_pos..self.dn {
            let d_t = self.base_diff_digit(t, m_cand, n_cand);
            let nt = ((d_t * inv_m0) % 10) as u8;
            if (self.n_masks[t] & (1u16 << nt)) == 0 {
                return None;
            }
            n_cand = n_cand.checked_add((nt as u128).checked_mul(self.pow10[t])?)?;
        }
        if n_cand < self.n_lo || n_cand > self.n_hi {
            return None;
        }
        if m_cand.checked_mul(n_cand) == Some(self.x) {
            if ((digit_sum(m_cand) * digit_sum(n_cand)) % 9) == self.sx_mod9 {
                return Some(n_cand);
            }
        }
        None
    }

    /// Recursive depth-first Hensel lifting from position j = 1 up to dm - 1.
    fn dfs(
        &mut self,
        j: usize,
        m_part: u128,
        n_part: u128,
        n0: i32,
        inv_m0: i32,
        sum_m_mod3: u8,
    ) -> Option<(u128, u128)> {
        if self.hit_limit {
            return None;
        }
        let p10_j = self.pow10[j];
        let base_d = self.base_diff_digit(j, m_part, n_part);
        let m_mask_j = self.m_masks[j];
        let n_mask_j = self.n_masks[j];

        if j == self.dm - 1 {
            // Most significant digit of m: m_cand is completely determined.
            for mj in 0..10u8 {
                if (m_mask_j & (1u16 << mj)) == 0 {
                    continue;
                }
                if (sum_m_mod3 + mj) % 3 == 0 {
                    continue;
                }
                let m_cand = m_part + (mj as u128) * p10_j;
                if m_cand < self.m_lo || m_cand > self.m_hi {
                    continue;
                }
                if m_cand % 7 == 0 {
                    continue;
                }
                self.branches += 1;
                if self.branches > self.max_branches {
                    self.hit_limit = true;
                    return None;
                }

                let nj = ((base_d - (mj as i32) * n0).rem_euclid(10) * inv_m0) % 10;
                if (n_mask_j & (1u16 << nj)) == 0 {
                    continue;
                }
                let n_next = n_part + (nj as u128) * p10_j;
                if self.dn == self.dm {
                    if n_next >= self.n_lo
                        && n_next <= self.n_hi
                        && m_cand.checked_mul(n_next) == Some(self.x)
                    {
                        return Some((m_cand, n_next));
                    }
                } else if let Some(n_full) = self.lift_remaining_n(m_cand, n_next, inv_m0, j + 1) {
                    return Some((m_cand, n_full));
                }
            }
            return None;
        }

        // Intermediate digit position: pick mj, deduce unique nj, prune via u16 bitmask.
        for mj in 0..10u8 {
            if (m_mask_j & (1u16 << mj)) == 0 {
                continue;
            }
            let nj = ((base_d - (mj as i32) * n0).rem_euclid(10) * inv_m0) % 10;
            if (n_mask_j & (1u16 << nj)) == 0 {
                continue;
            }
            let next_m = m_part + (mj as u128) * p10_j;
            let next_n = n_part + (nj as u128) * p10_j;
            if let Some(ans) = self.dfs(j + 1, next_m, next_n, n0, inv_m0, (sum_m_mod3 + mj) % 3) {
                return Some(ans);
            }
            if self.hit_limit {
                return None;
            }
        }
        None
    }
}

/// Runs Base-10 Hensel lifting on a single feasible (dm, dn) length case.
fn hensel_solve_case(
    x: u128,
    case: &LengthCaseInfo,
    max_branches: u64,
) -> (Option<u128>, Option<u128>, u64, bool) {
    let x0 = (x % 10) as u8;
    let pairs = unit_pairs_for(x0);
    if pairs.is_empty() {
        return (None, None, 0, false);
    }

    let max_pos = case.dm.max(case.dn);
    // Need pow10 up to max_pos (inclusive), which requires 10^max_pos <= u128::MAX (max_pos <= 38).
    if max_pos > 38 {
        return (None, None, 0, true);
    }

    let mut pow10 = Vec::with_capacity(max_pos + 1);
    let mut p = 1u128;
    for i in 0..=max_pos {
        pow10.push(p);
        if i < max_pos {
            p *= 10;
        }
    }

    let mut ctx = HenselContext {
        x,
        dm: case.dm,
        dn: case.dn,
        m_lo: case.m_lo,
        m_hi: case.m_hi,
        n_lo: case.n_lo,
        n_hi: case.n_hi,
        m_masks: &case.m_masks,
        n_masks: &case.n_masks,
        pow10,
        sx_mod9: digit_sum(x) % 9,
        max_branches,
        branches: 0,
        hit_limit: false,
    };

    // Fast path for 2-digit m: directly iterate allowed 2-digit primes and lift n.
    if case.dm == 2 {
        for &(m0, n0) in pairs {
            if (case.m_masks[0] & (1u16 << m0)) == 0 || (case.n_masks[0] & (1u16 << n0)) == 0 {
                continue;
            }
            let inv_m0 = inv_mod10(m0) as i32;
            for &m1 in allowed_m1_2digit(m0) {
                if (case.m_masks[1] & (1u16 << m1)) == 0 {
                    continue;
                }
                let m_cand = (10 * m1 + m0) as u128;
                if m_cand < case.m_lo || m_cand > case.m_hi {
                    continue;
                }
                ctx.branches += 1;
                if let Some(n_full) = ctx.lift_remaining_n(m_cand, n0 as u128, inv_m0, 1) {
                    return (Some(m_cand), Some(n_full), ctx.branches, false);
                }
            }
        }
        return (None, None, ctx.branches, false);
    }

    // General path for dm >= 3.
    for &(m0, n0) in pairs {
        if (case.m_masks[0] & (1u16 << m0)) == 0 || (case.n_masks[0] & (1u16 << n0)) == 0 {
            continue;
        }
        let inv_m0 = inv_mod10(m0) as i32;
        if let Some((mf, nf)) = ctx.dfs(1, m0 as u128, n0 as u128, n0 as i32, inv_m0, m0 % 3) {
            return (Some(mf), Some(nf), ctx.branches, false);
        }
        if ctx.hit_limit {
            return (None, None, ctx.branches, true);
        }
    }

    (None, None, ctx.branches, false)
}

// =============================================================================
// Main 7-Stage Factorization Pipeline
// =============================================================================

/// Factors any k-digit semiprime x (4 <= x <= u128::MAX) with full step-by-step
/// digit-constraint telemetry.
pub fn factor_k_digit_semiprime(x: u128) -> FactorizationReport {
    let t_start = Instant::now();

    if x < 4 {
        return FactorizationReport {
            x,
            k: count_digits(x),
            is_valid_semiprime: false,
            status_message: "Input must be an integer >= 4 (the smallest semiprime is 4 = 2 * 2)."
                .to_string(),
            m: None,
            n: None,
            dm: None,
            dn: None,
            method_used: "Input Validation".to_string(),
            elapsed_ms: t_start.elapsed().as_secs_f64() * 1000.0,
            total_branches: 0,
            initial_space: 0.0,
            stages: Vec::new(),
            length_cases: Vec::new(),
            lifting_trace: Vec::new(),
        };
    }

    let s_x = x.to_string();
    let k = s_x.len();
    let x0 = (x % 10) as u8;
    let x1 = if k >= 2 { ((x / 10) % 10) as u8 } else { 0 };
    let x_msd = s_x.as_bytes()[0] - b'0';
    let sx = digit_sum(x);
    let r = isqrt_u128(x);

    let mut stages: Vec<StageRecord> = Vec::new();
    let mut length_cases: Vec<LengthCaseInfo> = Vec::new();

    // Quick primality reject: a prime number cannot be a semiprime.
    if is_prime(x) {
        return FactorizationReport {
            x,
            k,
            is_valid_semiprime: false,
            status_message: format!(
                "Number {} is itself prime and therefore not a semiprime.",
                format_u128_commas(x)
            ),
            m: None,
            n: None,
            dm: None,
            dn: None,
            method_used: "Miller-Rabin Primality Test".to_string(),
            elapsed_ms: t_start.elapsed().as_secs_f64() * 1000.0,
            total_branches: 0,
            initial_space: 0.0,
            stages,
            length_cases,
            lifting_trace: Vec::new(),
        };
    }

    // -------------------------------------------------------------------------
    // Stage 0: Unconstrained Initial Search Space
    // -------------------------------------------------------------------------
    let mut raw_len_pairs: Vec<(usize, usize)> = Vec::new();
    let max_dm_raw = (k + 1) / 2;
    for dm in 1..=max_dm_raw {
        for total_d in [k, k + 1] {
            if total_d > dm {
                let dn = total_d - dm;
                if dn >= dm && !raw_len_pairs.contains(&(dm, dn)) {
                    raw_len_pairs.push((dm, dn));
                }
            }
        }
    }
    raw_len_pairs.sort_unstable();

    let mut initial_space: f64 = 0.0;
    for &(dm, dn) in &raw_len_pairs {
        let cnt_m = 9.0 * 10f64.powi((dm - 1) as i32);
        let cnt_n = 9.0 * 10f64.powi((dn - 1) as i32);
        initial_space += cnt_m * cnt_n;
    }

    let raw_len_str = raw_len_pairs
        .iter()
        .map(|(dm, dn)| format!("({},{})", dm, dn))
        .collect::<Vec<_>>()
        .join(", ");
    let min_dn_raw = raw_len_pairs.iter().map(|&(_, dn)| dn).min().unwrap_or(1);

    stages.push(StageRecord {
        step: 0,
        title: "Unconstrained Initial Space".to_string(),
        allowed_lengths: raw_len_str,
        m_digit_ranges: format!("MSD ∈ {{1..9}} | Other ∈ {{0..9}} (length 1..{})", max_dm_raw),
        n_digit_ranges: format!(
            "MSD ∈ {{1..9}} | Other ∈ {{0..9}} (length {}..{})",
            min_dn_raw, k
        ),
        remaining_space: initial_space,
        reduction_pct: 0.0,
        explanation: format!(
            "Input x = {} has k = {} digits (MSD={}, x1={}, x0={}, S(x)={}). Fundamental product length constraint: d_m + d_n ∈ {{{}, {}}} with d_m <= d_n.",
            format_u128_commas(x),
            k,
            x_msd,
            x1,
            x0,
            sx,
            k,
            k + 1
        ),
    });

    // -------------------------------------------------------------------------
    // Stage 1: Single-Digit Prime Factor Digit Rules (m ∈ {2, 3, 5, 7})
    // -------------------------------------------------------------------------
    let small_match: Option<(u128, String, String)> = if (x0 % 2) == 0 {
        let n_cand = x / 2;
        let dn_exact = if x_msd < 2 { k - 1 } else { k };
        let n0_hint = if n_cand > 5 {
            match x0 {
                2 => "n0=1".to_string(),
                4 => "n0=7".to_string(),
                6 => "n0=3".to_string(),
                8 => "n0=9".to_string(),
                _ => format!("n0={}", n_cand % 10),
            }
        } else {
            format!("n0={}", n_cand)
        };
        Some((
            2,
            "Even units digit (x0 ∈ {0,2,4,6,8})".to_string(),
            format!("Locked m=2 -> {} and d_n={}", n0_hint, dn_exact),
        ))
    } else if (sx % 3) == 0 {
        let n_cand = x / 3;
        let dn_exact = if x_msd < 3 { k - 1 } else { k };
        let n0_hint = if n_cand > 5 {
            format!("n0=(7*x0) mod 10 = {}", (7 * x0) % 10)
        } else {
            format!("n0={}", n_cand)
        };
        Some((
            3,
            format!("Digit sum divisible by 3 (S(x)={})", sx),
            format!("Locked m=3 -> {} and d_n={}", n0_hint, dn_exact),
        ))
    } else if x0 == 5 {
        let n_cand = x / 5;
        let dn_exact = if x_msd < 5 { k - 1 } else { k };
        let n0_hint = if n_cand > 5 {
            let mapped = match x1 % 5 {
                0 => "1",
                1 => "3",
                3 => "7",
                4 => "9",
                _ => "?",
            };
            format!("n0={} (from x1 mod 5 = {})", mapped, x1 % 5)
        } else {
            format!("n0={}", n_cand)
        };
        Some((
            5,
            "Units digit equals 5 (x0 = 5)".to_string(),
            format!("Locked m=5 -> {} and d_n={}", n0_hint, dn_exact),
        ))
    } else if divisible_by_7_digit_rule(x) {
        let n_cand = x / 7;
        let dn_exact = if x_msd < 7 { k - 1 } else { k };
        let n0_hint = if n_cand > 7 {
            format!("n0=(3*x0) mod 10 = {}", (3 * x0) % 10)
        } else {
            format!("n0={}", n_cand)
        };
        Some((
            7,
            "Alternating 3-digit block sum divisible by 7".to_string(),
            format!("Locked m=7 -> {} and d_n={}", n0_hint, dn_exact),
        ))
    } else {
        None
    };

    if let Some((m_val, rule_desc, detail_desc)) = small_match {
        let n_val = x / m_val;
        let dm_val = count_digits(m_val);
        let dn_val = count_digits(n_val);
        let m_exact = digit_masks_from_interval(m_val, m_val, dm_val);
        let n_exact = digit_masks_from_interval(n_val, n_val, dn_val);
        let valid_sp = is_prime(m_val) && is_prime(n_val);

        length_cases.push(LengthCaseInfo {
            dm: dm_val,
            dn: dn_val,
            status: if valid_sp {
                "Solution Found".to_string()
            } else {
                "Eliminated (n composite)".to_string()
            },
            m_lo: m_val,
            m_hi: m_val,
            n_lo: n_val,
            n_hi: n_val,
            m_masks: m_exact.clone(),
            n_masks: n_exact.clone(),
            branches_checked: 0,
            note: detail_desc.clone(),
        });

        stages.push(StageRecord {
            step: 1,
            title: format!("Direct Digit Divisibility Rule (m = {})", m_val),
            allowed_lengths: format!("({},{})", dm_val, dn_val),
            m_digit_ranges: format_number_masks(&m_exact, "m"),
            n_digit_ranges: format_number_masks(&n_exact, "n"),
            remaining_space: 1.0,
            reduction_pct: calc_reduction(initial_space, 1.0),
            explanation: format!(
                "{}. {}. Exact quotient n = {} determined immediately.",
                rule_desc,
                detail_desc,
                format_u128_commas(n_val)
            ),
        });

        let trace = build_hensel_trace(x, m_val, n_val);
        let elapsed_ms = t_start.elapsed().as_secs_f64() * 1000.0;
        let status_message = if valid_sp {
            format!(
                "Valid semiprime factored: {} = {} × {}",
                format_u128_commas(x),
                format_u128_commas(m_val),
                format_u128_commas(n_val)
            )
        } else {
            format!(
                "Not a semiprime: {} = {} × {}, where {} is composite.",
                format_u128_commas(x),
                format_u128_commas(m_val),
                format_u128_commas(n_val),
                format_u128_commas(n_val)
            )
        };

        return FactorizationReport {
            x,
            k,
            is_valid_semiprime: valid_sp,
            status_message,
            m: Some(m_val),
            n: Some(n_val),
            dm: Some(dm_val),
            dn: Some(dn_val),
            method_used: format!("Direct Digit Rule (single-digit prime m = {})", m_val),
            elapsed_ms,
            total_branches: 0,
            initial_space,
            stages,
            length_cases,
            lifting_trace: trace,
        };
    }

    // Passed Stage 1 => gcd(x, 210) = 1 => d_m >= 2 and m0, n0 ∈ {1, 3, 7, 9}.
    let len_pairs_ge2: Vec<(usize, usize)> = raw_len_pairs
        .iter()
        .copied()
        .filter(|&(dm, _)| dm >= 2)
        .collect();

    let mut space_after_s1: f64 = 0.0;
    for &(dm, dn) in &len_pairs_ge2 {
        let cnt_m = 9.0 * 10f64.powi((dm - 2) as i32) * 4.0;
        let cnt_n = 9.0 * 10f64.powi((dn - 2) as i32) * 4.0;
        space_after_s1 += cnt_m * cnt_n;
    }

    stages.push(StageRecord {
        step: 1,
        title: "Eliminate Single-Digit Primes {2, 3, 5, 7}".to_string(),
        allowed_lengths: len_pairs_ge2
            .iter()
            .map(|(dm, dn)| format!("({},{})", dm, dn))
            .collect::<Vec<_>>()
            .join(", "),
        m_digit_ranges: "MSD ∈ {1..9} | Middle ∈ {0..9} | m0 ∈ {1,3,7,9}".to_string(),
        n_digit_ranges: "MSD ∈ {1..9} | Middle ∈ {0..9} | n0 ∈ {1,3,7,9}".to_string(),
        remaining_space: space_after_s1,
        reduction_pct: calc_reduction(initial_space, space_after_s1),
        explanation: "None of the digit rules for 2, 3, 5, or 7 apply; hence gcd(x, 210) = 1, all d_m = 1 cases are eliminated, and both factors satisfy m, n >= 11 with units digits in {1, 3, 7, 9}.".to_string(),
    });

    // -------------------------------------------------------------------------
    // Stage 2A: Perfect-Square Semiprime Probe (m = n = sqrt(x))
    // -------------------------------------------------------------------------
    let sq_digit_ok = (x0 == 1 || x0 == 9)
        && (sx % 3 == 1)
        && (x % 4 == 1)
        && matches!(sx % 9, 1 | 4 | 7);
    if sq_digit_ok && r.checked_mul(r) == Some(x) {
        let d_r = count_digits(r);
        let r_exact = digit_masks_from_interval(r, r, d_r);
        let valid_sp = is_prime(r);

        length_cases.push(LengthCaseInfo {
            dm: d_r,
            dn: d_r,
            status: if valid_sp {
                "Solution Found".to_string()
            } else {
                "Eliminated (root composite)".to_string()
            },
            m_lo: r,
            m_hi: r,
            n_lo: r,
            n_hi: r,
            m_masks: r_exact.clone(),
            n_masks: r_exact.clone(),
            branches_checked: 1,
            note: "Prime square (m = n = sqrt(x))".to_string(),
        });

        stages.push(StageRecord {
            step: 2,
            title: "Perfect Square Check (m = n)".to_string(),
            allowed_lengths: format!("({},{})", d_r, d_r),
            m_digit_ranges: format_number_masks(&r_exact, "m"),
            n_digit_ranges: format_number_masks(&r_exact, "n"),
            remaining_space: 1.0,
            reduction_pct: calc_reduction(initial_space, 1.0),
            explanation: format!(
                "Square digit preconditions met (x0 ∈ {{1,9}}, S(x) ≡ 1 mod 3, x ≡ 1 mod 4) and {}² = {}.",
                format_u128_commas(r),
                format_u128_commas(x)
            ),
        });

        let trace = build_hensel_trace(x, r, r);
        let elapsed_ms = t_start.elapsed().as_secs_f64() * 1000.0;
        let status_message = if valid_sp {
            format!(
                "Valid semiprime (prime square): {} = {} × {}",
                format_u128_commas(x),
                format_u128_commas(r),
                format_u128_commas(r)
            )
        } else {
            format!(
                "Not a semiprime: {} = {}², where {} is composite.",
                format_u128_commas(x),
                format_u128_commas(r),
                format_u128_commas(r)
            )
        };

        return FactorizationReport {
            x,
            k,
            is_valid_semiprime: valid_sp,
            status_message,
            m: Some(r),
            n: Some(r),
            dm: Some(d_r),
            dn: Some(d_r),
            method_used: "Digit-Preconditioned Perfect Square Test".to_string(),
            elapsed_ms,
            total_branches: 1,
            initial_space,
            stages,
            length_cases,
            lifting_trace: trace,
        };
    }

    // -------------------------------------------------------------------------
    // Stage 2B: Determine Valid (d_m, d_n) Cases & Mutual Interval Tightening
    // -------------------------------------------------------------------------
    let max_dm = count_digits(r);
    let mut surviving_indices: Vec<usize> = Vec::new();

    for &(dm, dn) in &len_pairs_ge2 {
        if dm > max_dm {
            length_cases.push(LengthCaseInfo {
                dm,
                dn,
                status: "Eliminated".to_string(),
                m_lo: 0,
                m_hi: 0,
                n_lo: 0,
                n_hi: 0,
                m_masks: Vec::new(),
                n_masks: Vec::new(),
                branches_checked: 0,
                note: format!("m <= sqrt(x) = {} restricts d_m <= {}.", format_u128_commas(r), max_dm),
            });
            continue;
        }

        let (p_min_m, p_max_m) = match prime_bounds_for_digits(dm) {
            Some(b) => b,
            None => continue,
        };
        let (p_min_n, p_max_n) = match prime_bounds_for_digits(dn) {
            Some(b) => b,
            None => continue,
        };

        let mut m_lo = 11u128.max(p_min_m);
        let mut m_hi = p_max_m.min(r);
        let mut n_lo = (r + 1).max(p_min_n);
        let mut n_hi = p_max_n.min(x / 11);

        let mut valid_case = true;
        for _ in 0..3 {
            if m_lo > m_hi || n_lo > n_hi {
                valid_case = false;
                break;
            }
            m_lo = m_lo.max(ceil_div(x, n_hi));
            m_hi = m_hi.min(x / n_lo);
            if m_lo > m_hi {
                valid_case = false;
                break;
            }
            if dm <= 9 {
                match next_prime_ge(m_lo) {
                    Some(p) => m_lo = p,
                    None => {
                        valid_case = false;
                        break;
                    }
                }
                m_hi = prev_prime_le(m_hi);
            }
            if m_lo > m_hi {
                valid_case = false;
                break;
            }

            n_lo = n_lo.max(ceil_div(x, m_hi));
            n_hi = n_hi.min(x / m_lo);
            if n_lo > n_hi {
                valid_case = false;
                break;
            }
            if dn <= 9 {
                match next_prime_ge(n_lo) {
                    Some(p) => n_lo = p,
                    None => {
                        valid_case = false;
                        break;
                    }
                }
                n_hi = prev_prime_le(n_hi);
            }
            if n_lo > n_hi {
                valid_case = false;
                break;
            }
        }

        if !valid_case {
            length_cases.push(LengthCaseInfo {
                dm,
                dn,
                status: "Eliminated".to_string(),
                m_lo: 0,
                m_hi: 0,
                n_lo: 0,
                n_hi: 0,
                m_masks: Vec::new(),
                n_masks: Vec::new(),
                branches_checked: 0,
                note: "Product interval does not overlap x.".to_string(),
            });
            continue;
        }

        let mut m_masks = digit_masks_from_interval(m_lo, m_hi, dm);
        let mut n_masks = digit_masks_from_interval(n_lo, n_hi, dn);
        m_masks[0] &= COPRIME10_MASK;
        n_masks[0] &= COPRIME10_MASK;

        let idx = length_cases.len();
        length_cases.push(LengthCaseInfo {
            dm,
            dn,
            status: "Allowed".to_string(),
            m_lo,
            m_hi,
            n_lo,
            n_hi,
            m_masks,
            n_masks,
            branches_checked: 0,
            note: format!(
                "m ∈ [{}, {}], n ∈ [{}, {}]",
                format_u128_commas(m_lo),
                format_u128_commas(m_hi),
                format_u128_commas(n_lo),
                format_u128_commas(n_hi)
            ),
        });
        surviving_indices.push(idx);
    }

    let mut space_after_s2: f64 = 0.0;
    for &idx in &surviving_indices {
        let c = &length_cases[idx];
        let real_m = (((c.m_hi - c.m_lo) as f64) * 0.4 + 2.0).max(1.0);
        let real_n = (((c.n_hi - c.n_lo) as f64) * 0.4 + 2.0).max(1.0);
        space_after_s2 += real_m * real_n;
    }

    let surv_len_str = if surviving_indices.is_empty() {
        "None".to_string()
    } else {
        surviving_indices
            .iter()
            .map(|&i| format!("({},{})", length_cases[i].dm, length_cases[i].dn))
            .collect::<Vec<_>>()
            .join(", ")
    };

    stages.push(StageRecord {
        step: 2,
        title: "Determine Valid Digit Lengths & Interval Bounds".to_string(),
        allowed_lengths: surv_len_str.clone(),
        m_digit_ranges: format_aggregated_cases(&length_cases, true),
        n_digit_ranges: format_aggregated_cases(&length_cases, false),
        remaining_space: space_after_s2,
        reduction_pct: calc_reduction(initial_space, space_after_s2),
        explanation: format!(
            "Not a perfect square (floor(sqrt(x)) = {}). Mutual tightening on 11 <= m <= {} < n <= {} leaves {} feasible (d_m, d_n) case(s) and restricts leading digits.",
            format_u128_commas(r),
            format_u128_commas(r),
            format_u128_commas(x / 11),
            surviving_indices.len()
        ),
    });

    if surviving_indices.is_empty() {
        return FactorizationReport {
            x,
            k,
            is_valid_semiprime: false,
            status_message: format!(
                "No feasible digit-length configuration exists for {}.",
                format_u128_commas(x)
            ),
            m: None,
            n: None,
            dm: None,
            dn: None,
            method_used: "Interval Elimination".to_string(),
            elapsed_ms: t_start.elapsed().as_secs_f64() * 1000.0,
            total_branches: 0,
            initial_space,
            stages,
            length_cases,
            lifting_trace: Vec::new(),
        };
    }

    // -------------------------------------------------------------------------
    // Stage 3: Lock Units-Digit Pairs (m0, n0) from x0 & Structural Pruning
    // -------------------------------------------------------------------------
    let valid_u_pairs = unit_pairs_for(x0);
    let u_pairs_str = valid_u_pairs
        .iter()
        .map(|(a, b)| format!("({},{})", a, b))
        .collect::<Vec<_>>()
        .join(", ");

    for &idx in &surviving_indices {
        let c = &mut length_cases[idx];
        if c.dm == 2 {
            let mut allowed_tens_mask = 0u16;
            for &(m0_u, _) in valid_u_pairs {
                if (c.m_masks[0] & (1u16 << m0_u)) != 0 {
                    for &t in allowed_m1_2digit(m0_u) {
                        allowed_tens_mask |= 1u16 << t;
                    }
                }
            }
            c.m_masks[1] &= allowed_tens_mask;
        } else if c.dm == 3 && c.m_masks[2] == (1u16 << 2) {
            // In [200, 299], 201, 203, 207, 209 are all composite => m1 != 0.
            c.m_masks[1] &= !(1u16 << 0);
        }
    }

    let space_after_s3 = (space_after_s2 / 4.0).max(1.0);
    stages.push(StageRecord {
        step: 3,
        title: format!("Lock Units-Digit Pairs (m0, n0) from x0 = {}", x0),
        allowed_lengths: surv_len_str.clone(),
        m_digit_ranges: format_aggregated_cases(&length_cases, true),
        n_digit_ranges: format_aggregated_cases(&length_cases, false),
        remaining_space: space_after_s3,
        reduction_pct: calc_reduction(initial_space, space_after_s3),
        explanation: format!(
            "From m0*n0 ≡ {} (mod 10), only 4 ordered unit pairs are valid: {{{}}}. Fixing m0 uniquely determines n0 (96% reduction from 100 raw unit pairs).",
            x0, u_pairs_str
        ),
    });

    // -------------------------------------------------------------------------
    // Stage 4: Universal Tens-Digit Parity Law & Unique Modular Lock on n1
    // -------------------------------------------------------------------------
    let parity_txt = if x1 % 2 == 0 {
        "same parity (both even or both odd)"
    } else {
        "opposite parity (one even and one odd)"
    };
    let space_after_s4 = (space_after_s3 / 10.0).max(1.0);
    stages.push(StageRecord {
        step: 4,
        title: format!("Tens-Digit Parity Law & Unique n1 Lock (x1 = {})", x1),
        allowed_lengths: surv_len_str.clone(),
        m_digit_ranges: format_aggregated_cases(&length_cases, true),
        n_digit_ranges: format!(
            "{}  [n1 unique given m1]",
            format_aggregated_cases(&length_cases, false)
        ),
        remaining_space: space_after_s4,
        reduction_pct: calc_reduction(initial_space, space_after_s4),
        explanation: format!(
            "Because carry c1 = floor(m0*n0/10) is always even and x1 = {}, m1 and n1 must have {}. Moreover, n1 ≡ (x1 - c1 - m1*n0)*inv10(m0) (mod 10) uniquely locks n1 (10x reduction).",
            x1, parity_txt
        ),
    });

    // -------------------------------------------------------------------------
    // Stage 5: W_30 Digit-Sum Filter (mod 3 & mod 9) & Mod-7 Sieve
    // -------------------------------------------------------------------------
    let sx_mod3 = sx % 3;
    let sx_mod9 = sx % 9;
    let mod3_rule = if sx_mod3 == 1 {
        "S(m) ≡ S(n) (mod 3) (both 1 or both 2)"
    } else {
        "S(m) ≢ S(n) (mod 3) (one is 1 and the other is 2)"
    };

    let mut effective_m_space: f64 = 0.0;
    for &idx in &surviving_indices {
        let c = &length_cases[idx];
        let span_m = (c.m_hi - c.m_lo + 1) as f64;
        // Density of integers coprime to 210 is phi(210)/210 = 48/210.
        effective_m_space += (span_m * (48.0 / 210.0) + 1.0).max(1.0);
    }
    let space_after_s5 = space_after_s4.min(effective_m_space.max(1.0));

    stages.push(StageRecord {
        step: 5,
        title: "W_30 Digit-Sum Filter (mod 3 & 9) + Mod-7 Sieve".to_string(),
        allowed_lengths: surv_len_str.clone(),
        m_digit_ranges: format!(
            "{}  [S(m) ≢ 0 mod 3]",
            format_aggregated_cases(&length_cases, true)
        ),
        n_digit_ranges: format!(
            "{}  [S(m)·S(n) ≡ S(x) mod 9]",
            format_aggregated_cases(&length_cases, false)
        ),
        remaining_space: space_after_s5,
        reduction_pct: calc_reduction(initial_space, space_after_s5),
        explanation: format!(
            "With S(x) = {} (mod 3 = {}, mod 9 = {}): {}. Under Base-10 lifting, each W_210 candidate m determines at most one unique companion n.",
            sx, sx_mod3, sx_mod9, mod3_rule
        ),
    });

    // -------------------------------------------------------------------------
    // Stage 6: Base-10 Hensel Lifting (+ Hybrid Fermat / Pollard-Rho for k >= 15)
    // -------------------------------------------------------------------------
    let mut found_m: Option<u128> = None;
    let mut found_n: Option<u128> = None;
    let mut total_branches: u64 = 0;
    let mut method_used = "Base-10 Hensel Lifting with u16 Digit Bitmasks".to_string();

    // Sort feasible cases smallest-m-span first so unbalanced semiprimes finish instantly.
    let mut ordered_indices = surviving_indices.clone();
    ordered_indices.sort_by_key(|&i| {
        let c = &length_cases[i];
        (c.dm, c.m_hi - c.m_lo)
    });

    // Native Rust easily executes pure Hensel lifting up to dm <= 7 (~14-digit semiprimes).
    let hensel_dm_cap: usize = if k <= 14 { 7 } else { 6 };
    let mut need_large_accel = false;

    for &idx in &ordered_indices {
        let dm_c = length_cases[idx].dm;
        if dm_c <= hensel_dm_cap {
            let (mf, nf, br, limited) = hensel_solve_case(x, &length_cases[idx], 1_500_000);
            length_cases[idx].branches_checked = br;
            total_branches += br;
            if let (Some(m_val), Some(n_val)) = (mf, nf) {
                found_m = Some(m_val);
                found_n = Some(n_val);
                length_cases[idx].status = "Solution Found".to_string();
                break;
            }
            if limited {
                need_large_accel = true;
            }
        } else {
            need_large_accel = true;
        }
    }

    if found_m.is_none() && need_large_accel {
        if let Some((m_val, n_val)) = fermat_factor_fast(x, 2000) {
            found_m = Some(m_val);
            found_n = Some(n_val);
            method_used = "Digit Constraints + Fermat Accelerator (factors near sqrt(x))".to_string();
        } else {
            let fac = pollard_rho_brent(x);
            let other = x / fac;
            let (m_val, n_val) = if fac <= other { (fac, other) } else { (other, fac) };
            found_m = Some(m_val);
            found_n = Some(n_val);
            method_used = "Digit Constraints + Brent Pollard-Rho Accelerator (large k)".to_string();
        }

        if let (Some(m_val), Some(n_val)) = (found_m, found_n) {
            let dm_f = count_digits(m_val);
            let dn_f = count_digits(n_val);
            for &idx in &surviving_indices {
                if length_cases[idx].dm == dm_f && length_cases[idx].dn == dn_f {
                    length_cases[idx].status = "Solution Found".to_string();
                }
            }
        }
    }

    if let (Some(m_val), Some(n_val)) = (found_m, found_n) {
        let dm_f = count_digits(m_val);
        let dn_f = count_digits(n_val);
        let m_exact = digit_masks_from_interval(m_val, m_val, dm_f);
        let n_exact = digit_masks_from_interval(n_val, n_val, dn_f);
        let valid_sp = is_prime(m_val) && is_prime(n_val) && m_val.checked_mul(n_val) == Some(x);

        stages.push(StageRecord {
            step: 6,
            title: "Base-10 Hensel Lifting & Final Digit Lock".to_string(),
            allowed_lengths: format!("({},{})", dm_f, dn_f),
            m_digit_ranges: format_number_masks(&m_exact, "m"),
            n_digit_ranges: format_number_masks(&n_exact, "n"),
            remaining_space: 1.0,
            reduction_pct: calc_reduction(initial_space, 1.0),
            explanation: format!(
                "After inspecting {} digit branch(es) via {}, all digits are uniquely locked: m = {} ({}d) and n = {} ({}d).",
                format_u128_commas(total_branches as u128),
                method_used,
                format_u128_commas(m_val),
                dm_f,
                format_u128_commas(n_val),
                dn_f
            ),
        });

        let trace = build_hensel_trace(x, m_val, n_val);
        let elapsed_ms = t_start.elapsed().as_secs_f64() * 1000.0;
        let status_message = if valid_sp {
            format!(
                "Valid semiprime factored: {} = {} × {}",
                format_u128_commas(x),
                format_u128_commas(m_val),
                format_u128_commas(n_val)
            )
        } else {
            format!(
                "Factored as {} = {} × {}, but input is NOT a semiprime (at least one factor is composite).",
                format_u128_commas(x),
                format_u128_commas(m_val),
                format_u128_commas(n_val)
            )
        };

        return FactorizationReport {
            x,
            k,
            is_valid_semiprime: valid_sp,
            status_message,
            m: Some(m_val),
            n: Some(n_val),
            dm: Some(dm_f),
            dn: Some(dn_f),
            method_used,
            elapsed_ms,
            total_branches,
            initial_space,
            stages,
            length_cases,
            lifting_trace: trace,
        };
    }

    FactorizationReport {
        x,
        k,
        is_valid_semiprime: false,
        status_message: format!(
            "Failed to locate semiprime factors for {} (input may not be a semiprime).",
            format_u128_commas(x)
        ),
        m: None,
        n: None,
        dm: None,
        dn: None,
        method_used,
        elapsed_ms: t_start.elapsed().as_secs_f64() * 1000.0,
        total_branches,
        initial_space,
        stages,
        length_cases,
        lifting_trace: Vec::new(),
    }
}

// =============================================================================
// Built-in Unit Tests (Executed Automatically on GitHub Actions)
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_small_and_5digit_semiprimes() {
        let cases: &[(u128, u128)] = &[
            (2, 2),
            (2, 5),
            (3, 7),
            (11, 13),
            (7, 5003),       // 5-digit (1,4)
            (43, 1361),      // 5-digit (2,4)
            (73, 137),       // 5-digit (2,3) minimum
            (97, 997),       // 5-digit (2,3) maximum
            (127, 127),      // 5-digit square (3,3)
            (307, 317),      // 5-digit balanced hard (3,3)
        ];
        for &(m_exp, n_exp) in cases {
            let x = m_exp * n_exp;
            let rep = factor_k_digit_semiprime(x);
            assert!(rep.is_valid_semiprime, "Expected valid semiprime for {}", x);
            assert_eq!(rep.m, Some(m_exp));
            assert_eq!(rep.n, Some(n_exp));
            assert!(!rep.lifting_trace.is_empty());
            assert!(rep.lifting_trace.iter().all(|s| s.mod_check.starts_with("OK")));
        }
    }

    #[test]
    fn test_large_multi_digit_semiprimes() {
        let cases: &[(u128, u128)] = &[
            (2_999, 3_109),                     // 7-digit (4,4)
            (10_007, 10_009),                   // 9-digit (5,5)
            (100_003, 999_983),                 // 12-digit (6,6)
            (1_000_003, 1_000_033),             // 13-digit (7,7)
            (10_000_019, 100_000_007),          // 16-digit (8,9)
            (1_000_000_007, 1_000_000_009),     // 19-digit (10,10)
            (987_654_323, 1_000_000_007),       // 18-digit (9,10)
        ];
        for &(m_exp, n_exp) in cases {
            let x = m_exp * n_exp;
            let rep = factor_k_digit_semiprime(x);
            assert!(rep.is_valid_semiprime, "Failed large semiprime {}", x);
            assert_eq!(rep.m, Some(m_exp));
            assert_eq!(rep.n, Some(n_exp));
        }
    }

    #[test]
    fn test_non_semiprimes_rejected() {
        for &bad in &[0u128, 1, 2, 3, 10_007, 12_345, 99_999, 100_000] {
            let rep = factor_k_digit_semiprime(bad);
            assert!(!rep.is_valid_semiprime, "Should reject non-semiprime {}", bad);
        }
    }
}
