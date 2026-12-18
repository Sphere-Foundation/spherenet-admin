//! Exact SPHR ↔ lamports conversion for user-supplied amounts.
//!
//! Every `--amount <SPHR>` argument (and the HTTP `?amount=`) is parsed here
//! into a whole number of lamports with integer arithmetic only. Going through
//! `f64` silently loses lamports: `2.01 * 1e9` is `2009999999.9999998`, which
//! truncates to 2_009_999_999, and `-1` or `NaN` cast to `u64` become 0.

use solana_sdk::native_token::{sol_str_to_lamports, LAMPORTS_PER_SOL};

/// Decimal places in one SPHR (1 lamport = 10^-9 SPHR).
const SPHR_DECIMALS: usize = 9;

/// Parse a positive SPHR amount (`"1"`, `"2.01"`, `"0.000000001"`) into
/// lamports, exactly.
///
/// Accepts plain decimals only: ASCII digits with at most one `.` and at most
/// 9 digits after it (`"5"`, `"5."`, `".5"`, `"5.5"`). Rejects signs,
/// exponents, `NaN`/`inf`, sub-lamport precision, zero, and amounts above
/// `u64::MAX` lamports. Usable directly as a clap `value_parser`.
pub fn parse_sphr(s: &str) -> Result<u64, String> {
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    let is_digits = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    // `sol_str_to_lamports` below is lenient (it takes "", "+1" and "1.+5",
    // truncates extra decimals, and can panic on multibyte input), so the
    // whole syntax is checked here first.
    if (whole.is_empty() && frac.is_empty()) || !is_digits(whole) || !is_digits(frac) {
        return Err(format!(
            "'{s}' is not a SPHR amount (expected a positive decimal like 1 or 2.5)"
        ));
    }
    if frac.len() > SPHR_DECIMALS {
        return Err(format!(
            "'{s}' has more than {SPHR_DECIMALS} decimal places (1 lamport = 0.000000001 SPHR)"
        ));
    }

    let overflow = || {
        format!(
            "'{s}' exceeds the maximum of {} SPHR",
            format_sphr(u64::MAX)
        )
    };
    // The syntax is valid, so `None` here can only mean overflow.
    let lamports = sol_str_to_lamports(s).ok_or_else(overflow)?;

    if lamports == 0 {
        return Err(format!("'{s}' is zero; the amount must be greater than 0"));
    }
    Ok(lamports)
}

/// Format lamports as an exact SPHR decimal, without trailing zeros
/// (`1_500_000_000` -> `"1.5"`, `1` -> `"0.000000001"`).
pub fn format_sphr(lamports: u64) -> String {
    let whole = lamports / LAMPORTS_PER_SOL;
    let frac = lamports % LAMPORTS_PER_SOL;
    if frac == 0 {
        whole.to_string()
    } else {
        let frac = format!("{frac:0SPHR_DECIMALS$}");
        format!("{whole}.{}", frac.trim_end_matches('0'))
    }
}

#[cfg(test)]
mod tests {
    use super::{format_sphr, parse_sphr};

    #[test]
    fn parses_exact_lamports() {
        assert_eq!(parse_sphr("1"), Ok(1_000_000_000));
        assert_eq!(parse_sphr("0.000000001"), Ok(1));
        assert_eq!(parse_sphr("1.5"), Ok(1_500_000_000));
        assert_eq!(parse_sphr("007.250"), Ok(7_250_000_000));
        assert_eq!(parse_sphr("1.0"), Ok(1_000_000_000));
        assert_eq!(parse_sphr(".5"), Ok(500_000_000));
        assert_eq!(parse_sphr("5."), Ok(5_000_000_000));
    }

    #[test]
    fn has_no_float_rounding() {
        // Each of these truncates to one lamport short through f64.
        assert_eq!(parse_sphr("2.01"), Ok(2_010_000_000));
        assert_eq!(parse_sphr("1.005"), Ok(1_005_000_000));
        assert_eq!(parse_sphr("0.000000015"), Ok(15));
        // Beyond f64's 2^53 integer precision.
        assert_eq!(parse_sphr("9007199.254740993"), Ok(9_007_199_254_740_993));
    }

    #[test]
    fn accepts_the_maximum() {
        assert_eq!(parse_sphr("18446744073.709551615"), Ok(u64::MAX));
    }

    #[test]
    fn rejects_overflow() {
        for s in [
            "18446744073.709551616",
            "18446744074",
            "99999999999999999999999",
        ] {
            let err = parse_sphr(s).unwrap_err();
            assert!(err.contains("exceeds the maximum"), "{s}: {err}");
        }
    }

    #[test]
    fn rejects_sub_lamport_precision() {
        for s in ["1.0000000001", "0.0000000001", "0.0000000000"] {
            let err = parse_sphr(s).unwrap_err();
            assert!(err.contains("decimal places"), "{s}: {err}");
        }
    }

    #[test]
    fn rejects_zero() {
        for s in ["0", "0.0", "0.000000000", ".0", "0."] {
            let err = parse_sphr(s).unwrap_err();
            assert!(err.contains("greater than 0"), "{s}: {err}");
        }
    }

    #[test]
    fn rejects_non_decimals() {
        for s in [
            "-1",
            "+1",
            "-0.5",
            "NaN",
            "nan",
            "inf",
            "-inf",
            "1e9",
            "1E-3",
            "",
            ".",
            "..",
            "1.+5",
            "1.-5",
            "1.2.3",
            "1.aaaaaaaa€",
            " 1",
            "1 ",
            "1,000",
            "1_000",
            "0x10",
            "١",
        ] {
            let err = parse_sphr(s).unwrap_err();
            assert!(err.contains("is not a SPHR amount"), "{s:?}: {err}");
        }
    }

    #[test]
    fn formats_exactly() {
        assert_eq!(format_sphr(0), "0");
        assert_eq!(format_sphr(1), "0.000000001");
        assert_eq!(format_sphr(1_500_000_000), "1.5");
        assert_eq!(format_sphr(5_000_000_000), "5");
        assert_eq!(format_sphr(2_010_000_000), "2.01");
        // f64 would print 18446744073.709553.
        assert_eq!(format_sphr(u64::MAX), "18446744073.709551615");
    }

    #[test]
    fn format_round_trips() {
        for lamports in [1, 15, 2_010_000_000, 9_007_199_254_740_993, u64::MAX] {
            assert_eq!(parse_sphr(&format_sphr(lamports)), Ok(lamports));
        }
    }
}
