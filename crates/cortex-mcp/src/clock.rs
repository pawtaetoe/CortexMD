use vault_core::LocalTime;

// The local date (`YYYY-MM-DD`) and minute (`HH:MM`) a capture or session log is dated by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalMinute {
    pub date: String,
    pub time: String,
}

impl LocalMinute {
    pub fn local_time(&self) -> LocalTime<'_> {
        LocalTime {
            date: &self.date,
            time: &self.time,
        }
    }
}

// Where the tools read the time; tests inject a fixed one.
pub trait Clock: Send + Sync + 'static {
    fn now(&self) -> LocalMinute;
}

// The configured time zone: `TZ` on the server, the OS zone on desktop (docs/02 §3).
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> LocalMinute {
        let now = jiff::ZonedDateTime::now();
        LocalMinute {
            date: now.strftime("%Y-%m-%d").to_string(),
            time: now.strftime("%H:%M").to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock_gives_a_date_and_a_minute() {
        let now = SystemClock.now();
        assert!(vault_core::is_date(&now.date), "{now:?}");
        let (hours, minutes) = now.time.split_once(':').unwrap();
        assert!(hours.parse::<u8>().unwrap() < 24 && minutes.parse::<u8>().unwrap() < 60);
    }
}
