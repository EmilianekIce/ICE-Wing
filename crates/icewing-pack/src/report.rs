//! Zbieranie problemów i raport `build-report.txt`.

use std::fmt::Write;

/// Błędy parsowania (rekord pominięty lub niepełny) i ostrzeżenia (dane przyjęte z uwagą).
#[derive(Default)]
pub struct Issues {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl Issues {
    pub fn error(&mut self, s: impl Into<String>) {
        self.errors.push(s.into());
    }

    pub fn warn(&mut self, s: impl Into<String>) {
        self.warnings.push(s.into());
    }
}

/// Raport tekstowy złożony z sekcji z listami.
#[derive(Default)]
pub struct Report {
    text: String,
}

impl Report {
    pub fn line(&mut self, s: impl AsRef<str>) {
        self.text.push_str(s.as_ref());
        self.text.push('\n');
    }

    pub fn header(&mut self, title: &str) {
        let _ = write!(self.text, "\n== {title}\n");
    }

    /// Sekcja z liczbą i pełną listą (pozycje posortowane).
    pub fn list(&mut self, title: &str, items: &[String]) {
        let mut v = items.to_vec();
        v.sort();
        let _ = write!(self.text, "\n== {title}: {}\n", v.len());
        for i in v {
            let _ = writeln!(self.text, "  {i}");
        }
    }

    pub fn into_string(self) -> String {
        self.text
    }
}
