//! What the icon and its menu say.

/// The app's name, wherever Windows shows one.
pub const NAME: &str = "Rollcall";

/// How the service is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Starting,
    Stopped,
    /// There is no service.
    Missing,
}

pub fn status(state: State) -> &'static str {
    match state {
        State::Running => "Rollcall is running",
        State::Starting => "Rollcall is starting",
        State::Stopped => "Rollcall is stopped",
        State::Missing => "Rollcall isn't installed: run its installer again",
    }
}

/// The icon's tooltip.
pub fn tooltip(state: State) -> String {
    status(state).to_string()
}

/// The menu's one line that starts or stops it.
pub fn start_or_stop(state: State) -> &'static str {
    match state {
        State::Running => "Stop Rollcall",
        _ => "Start Rollcall",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_has_its_words() {
        for (state, said, line) in [
            (State::Running, "Rollcall is running", "Stop Rollcall"),
            (State::Starting, "Rollcall is starting", "Start Rollcall"),
            (State::Stopped, "Rollcall is stopped", "Start Rollcall"),
            (
                State::Missing,
                "Rollcall isn't installed: run its installer again",
                "Start Rollcall",
            ),
        ] {
            assert_eq!((status(state), start_or_stop(state)), (said, line));
            // Windows keeps 127 characters.
            assert!(tooltip(state).encode_utf16().count() < 128);
        }
    }
}
