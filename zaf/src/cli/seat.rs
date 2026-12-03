//! Where a verb that takes the Engineer's word is run from (design 0.6.2, M8): `zaf epic sign`
//! and `zaf board ruling` on an escalated question are refused inside Claude Code and with no
//! terminal on stdin. The environment and the terminal are read once, in [`Seat::here`], so a
//! test sets both without touching the process.

/// Where this process is run from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seat {
    /// `CLAUDECODE` is set: this process runs inside Claude Code.
    pub claude_code: bool,
    /// Stdin is a terminal.
    pub stdin_terminal: bool,
}

impl Seat {
    /// This process's own seat.
    pub fn here() -> Self {
        use std::io::IsTerminal;
        Self {
            claude_code: std::env::var_os("CLAUDECODE").is_some(),
            stdin_terminal: std::io::stdin().is_terminal(),
        }
    }

    /// Whether the Engineer's word is refused here: inside Claude Code, or with no terminal on
    /// stdin. Only the Engineer's own terminal gives it, and the chair and the hub give it too.
    pub fn refuses_the_engineers_word(self) -> bool {
        self.claude_code || !self.stdin_terminal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seat_refuses_inside_claude_code_or_without_a_terminal() {
        let seat = |claude_code, stdin_terminal| Seat {
            claude_code,
            stdin_terminal,
        };
        assert!(seat(true, true).refuses_the_engineers_word());
        assert!(seat(false, false).refuses_the_engineers_word());
        assert!(seat(true, false).refuses_the_engineers_word());
        assert!(!seat(false, true).refuses_the_engineers_word());
    }
}
