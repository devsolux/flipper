//! Reconnect delay for the outbound relay tunnel.
use std::time::Duration;

const FIRST_DELAY: Duration = Duration::from_secs(2);
const MAX_DELAY: Duration = Duration::from_secs(60);
/// Longer than any failed connection attempt, so only a working session resets the delay.
const HEALTHY_SESSION: Duration = Duration::from_secs(120);

pub struct Backoff(Duration);
impl Default for Backoff {
    fn default() -> Self {
        Self(FIRST_DELAY)
    }
}
impl Backoff {
    /// Delay before the next attempt, given how long the last one lasted.
    pub fn after(&mut self, session: Duration) -> Duration {
        if session >= HEALTHY_SESSION {
            self.0 = FIRST_DELAY;
        }
        let delay = self.0;
        self.0 = (delay * 2).min(MAX_DELAY);
        delay
    }
}
