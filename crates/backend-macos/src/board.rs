//! Board and SoC ids from the IODeviceTree, in the forms the core chip/board tables use.


/// `("j493", "t8112")` from either macOS strings (`"J493AP"`, `"arm-io,t8112"`) or
/// Linux-style ones (`"apple,j493"`, `"apple,t8112"`).
pub fn board_and_soc(compatible: &[String]) -> (Option<String>, Option<String>) {
    let is_soc = |s: &str| s.len() == 5 && s.starts_with('t') && s[1..].chars().all(|c| c.is_ascii_digit());
    let mut board = None;
    let mut soc = None;
    for c in compatible {
        let tail = c.rsplit(',').next().unwrap_or(c);
        if is_soc(tail) {
            soc.get_or_insert_with(|| tail.to_string());
        } else if let Some(b) = c.strip_suffix("AP").filter(|b| b.len() > 1 && b[1..].chars().all(|d| d.is_ascii_digit())) {
            board.get_or_insert_with(|| b.to_ascii_lowercase());
        } else if let Some(b) = c.strip_prefix("apple,").filter(|b| b.starts_with('j') && b[1..].chars().all(|d| d.is_ascii_digit())) {
            board.get_or_insert_with(|| b.to_string());
        }
    }
    (board, soc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_j493_strings() {
        // macOS 27.3 on the j493 (2026-12-05): root compatible, then root platform-name. arm-io's
        // compatible is "arm-io,t8110" (not the SoC), so RealHost leaves it out.
        let c = ["J493AP", "Mac14,7", "AppleARM", "t8112"].map(String::from);
        assert_eq!(board_and_soc(&c), (Some("j493".into()), Some("t8112".into())));
    }

    #[test]
    fn board_from_compatible() {
        let c = ["J493AP", "AppleARM", "arm-io,t8112", "arm-io,arm"].map(String::from);
        assert_eq!(board_and_soc(&c), (Some("j493".into()), Some("t8112".into())));
        let linux_style = ["apple,j493", "apple,t8112", "apple,arm-platform"].map(String::from);
        assert_eq!(board_and_soc(&linux_style), (Some("j493".into()), Some("t8112".into())));
        assert_eq!(board_and_soc(&[]), (None, None));
    }
}
