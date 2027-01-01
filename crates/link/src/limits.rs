//! Usage limits of the Claude subscription, taken from the headers of API replies.

/// Reply headers worth sending over the narrow up-link; the rest are dropped.
const KEEP: [&str; 8] = [
    "content-type", "request-id", "retry-after", "x-should-retry",
    "anthropic-ratelimit-unified-5h-utilization", "anthropic-ratelimit-unified-5h-reset",
    "anthropic-ratelimit-unified-7d-utilization", "anthropic-ratelimit-unified-7d-reset",
];

pub fn keep(header: &str) -> bool { KEEP.contains(&header) }

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Window {
    /// Share of the limit already used, in percent.
    pub used: f64,
    /// When the window resets, in Unix seconds.
    pub reset: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Limits { pub five_hours: Option<Window>, pub seven_days: Option<Window> }

impl Limits {
    /// Takes the newest figures from reply headers, one "name: value" per line. Replies without them change nothing.
    pub fn update(&mut self, head: &str) {
        let find = |window: &str, field: &str| {
            let name = format!("anthropic-ratelimit-unified-{window}-{field}");
            head.lines().filter_map(|l| l.split_once(": ")).find(|(k, _)| *k == name).map(|(_, v)| v)
        };
        let read = |window: &str| {
            let used = find(window, "utilization")?.parse::<f64>().ok().filter(|u| u.is_finite())? * 100.0;
            Some(Window { used, reset: find(window, "reset")?.parse().ok()? })
        };
        self.five_hours = read("5h").or(self.five_hours);
        self.seven_days = read("7d").or(self.seven_days);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLY: [(&str, &str); 7] = [
        ("content-type", "text/event-stream"),
        ("anthropic-ratelimit-unified-status", "allowed"),
        ("anthropic-ratelimit-unified-5h-utilization", "0.25"),
        ("anthropic-ratelimit-unified-5h-reset", "1798745400"),
        ("anthropic-ratelimit-unified-7d-utilization", "0.5"),
        ("anthropic-ratelimit-unified-7d-reset", "1798740000"),
        ("server", "cloudflare"),
    ];

    #[test]
    fn limits_survive_the_header_filter() {
        let head: Vec<String> = REPLY.iter().filter(|h| keep(h.0)).map(|(k, v)| format!("{k}: {v}")).collect();
        assert_eq!(head.len(), 5);
        let mut l = Limits::default();
        l.update(&head.join("\n"));
        assert_eq!(l.five_hours, Some(Window { used: 25.0, reset: 1798745400 }));
        assert_eq!(l.seven_days, Some(Window { used: 50.0, reset: 1798740000 }));
    }

    #[test]
    fn missing_or_bad_figures_keep_the_old_ones() {
        let old = Limits { five_hours: Some(Window { used: 25.0, reset: 9 }), seven_days: None };
        let mut l = old;
        l.update("content-type: application/json");
        l.update("anthropic-ratelimit-unified-5h-utilization: NaN\nanthropic-ratelimit-unified-5h-reset: 10");
        l.update("anthropic-ratelimit-unified-7d-utilization: 0.5");
        assert_eq!(l, old);
    }
}
