//! Only complete snapshots can establish that a previously seen event is gone.
//! Importing standalone files remains a separate, more permissive operation.
use super::{finalize_event_times, parse_event_property, ImportedIcsEvent};
use anyhow::{anyhow, ensure, Context, Result};

pub(crate) fn parse_subscription(text: &str) -> Result<Vec<ImportedIcsEvent>> {
    let mut calendar = Calendar::default();
    let mut logical = String::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        if let Some(rest) = line.strip_prefix([' ', '\t']) {
            ensure!(!logical.is_empty(), "ICS continuation without a property");
            logical.push_str(rest);
        } else {
            calendar.line(logical.trim())?;
            logical.clear();
            logical.push_str(line);
        }
    }
    calendar.line(logical.trim())?;
    ensure!(
        calendar.finished && calendar.version_seen,
        "Incomplete ICS calendar"
    );
    Ok(calendar.events)
}

#[derive(Default)]
struct Calendar {
    components: Vec<String>,
    current: Option<ImportedIcsEvent>,
    events: Vec<ImportedIcsEvent>,
    finished: bool,
    version_seen: bool,
}

impl Calendar {
    fn line(&mut self, line: &str) -> Result<()> {
        if line.is_empty() {
            return Ok(());
        }
        ensure!(!self.finished, "Unexpected data after END:VCALENDAR");
        let (key, value) = line.split_once(':').context("Malformed ICS property")?;
        let name = key
            .split(';')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        ensure!(
            !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
            "Invalid ICS property name"
        );
        if matches!(name.as_str(), "BEGIN" | "END") {
            ensure!(
                key.len() == name.len() && !value.is_empty(),
                "Invalid ICS boundary"
            );
            let component = value.to_ascii_uppercase();
            if name == "BEGIN" {
                self.begin(component)?;
            } else {
                self.end(&component)?;
            }
            return Ok(());
        }
        match self.components.last().map(String::as_str) {
            Some("VCALENDAR") => match name.as_str() {
                "VERSION" => {
                    ensure!(
                        !self.version_seen && value == "2.0",
                        "Expected one iCalendar 2.0 version"
                    );
                    self.version_seen = true;
                }
                "METHOD" => ensure!(
                    value.eq_ignore_ascii_case("PUBLISH"),
                    "Expected a complete published calendar"
                ),
                "UID" | "DTSTART" | "DTEND" | "RECURRENCE-ID" | "SUMMARY" => {
                    anyhow::bail!("Event property outside VEVENT")
                }
                _ => {}
            },
            Some("VEVENT") => {
                let event = self.current.as_mut().context("Missing VEVENT")?;
                let repeated = match name.as_str() {
                    "UID" => event.uid.is_some(),
                    "DTSTART" => event.has_start,
                    "DTEND" => event.has_end,
                    "RECURRENCE-ID" => event.recurrence_id.is_some(),
                    _ => false,
                };
                ensure!(!repeated, "Repeated event identity or time field");
                let property = format!("{name}{}", &line[name.len()..]);
                parse_event_property(&property, event)
                    .context("Invalid property in subscribed event")?;
            }
            // Alarm descriptions and timezone transitions belong to their
            // own components. They must never replace event data.
            Some(_) => {}
            None => anyhow::bail!("Expected BEGIN:VCALENDAR"),
        }
        Ok(())
    }

    fn begin(&mut self, component: String) -> Result<()> {
        let parent = self.components.last().map(String::as_str);
        match (parent, component.as_str()) {
            (None, "VCALENDAR") => {}
            (Some("VCALENDAR"), "VEVENT") => self.current = Some(ImportedIcsEvent::empty()),
            (Some("VCALENDAR"), "VTIMEZONE" | "VTODO" | "VJOURNAL" | "VFREEBUSY")
            | (Some("VEVENT" | "VTODO"), "VALARM")
            | (Some("VTIMEZONE"), "STANDARD" | "DAYLIGHT") => {}
            (Some(_), ext) if ext.starts_with("X-") && self.components.len() < 16 => {}
            _ => anyhow::bail!("Unexpected component in calendar subscription"),
        }
        self.components.push(component);
        Ok(())
    }

    fn end(&mut self, component: &str) -> Result<()> {
        ensure!(
            self.components.pop().as_deref() == Some(component),
            "Unbalanced ICS components"
        );
        match component {
            "VCALENDAR" => self.finished = true,
            "VEVENT" => {
                let mut item = self.current.take().context("Missing VEVENT")?;
                ensure!(item.has_start, "Subscribed event has no start time");
                ensure!(
                    !item.has_end || item.event.end >= item.event.start,
                    "Subscribed event ends before it starts"
                );
                finalize_event_times(&mut item);
                item.event.validate().map_err(|message| anyhow!(message))?;
                self.events.push(item);
            }
            _ => {}
        }
        Ok(())
    }
}
