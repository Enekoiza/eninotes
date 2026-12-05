//! Every user-facing string (es-ES, NFR-13), kept in one place.
use jiff::{Timestamp, tz::TimeZone};

pub const WINDOW_TITLE: &str = "Eninotes";
pub const DROP_HERE: &str = "Soltar aquí";
pub const SELECT_A_NOTE: &str = "Selecciona una nota";
pub const INBOX: &str = "Entrada";
pub const NEW_NOTE: &str = "Nueva nota";
pub const UNTITLED: &str = "Sin título";
pub const ERROR: &str = "No se ha podido completar la operación";
pub const DISMISS: &str = "Cerrar";

const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
];

/// A stored timestamp as `5 dic 2026, 10:00` in the given zone.
pub fn date_time(timestamp: &str, zone: &TimeZone) -> String {
    let Ok(timestamp) = timestamp.parse::<Timestamp>() else {
        return String::new();
    };
    let time = zone.to_datetime(timestamp);
    format!(
        "{} {} {}, {:02}:{:02}",
        time.day(),
        MONTHS[time.month() as usize - 1],
        time.year(),
        time.hour(),
        time.minute()
    )
}
