//! Oczyszczanie tekstów kart YASB do formatu tekstów paczki (jak xwing-data2).
//!
//! xwing-data2 zapisuje teksty bez HTML, ikony jako `[Nazwa]` (np. `[Force]`, `[Front Arc]`,
//! `[Critical Hit]`), a tekst fabularny osobno (`text`). Akapity (`%LINEBREAK%`, `<br>`, `<p>`)
//! zapisujemy jako `\n` (decyzja PLAN.md, etap 8b.1); xwing-data2 łączy je zwykle spacją.
//! YASB ma znaczniki `%FORCE%`, `%LINEBREAK%`, HTML (`<b>`, `<strong>`, `<i>`) i tekst
//! fabularny w `<i class = flavor_text>`. Uwagi redakcji YASB (`<i>Errata…</i>`,
//! `<i>Note…</i>`) nie są tekstem karty i są pomijane.

/// Znacznik YASB -> nazwa ikony w paczce (nazwy jak w xwing-data2; `CRIT` = `Critical Hit`).
pub const ICONS: &[(&str, &str)] = &[
    ("AGILITY", "Agility"),
    ("ASTROMECH", "Astromech"),
    ("BANKLEFT", "Bank Left"),
    ("BANKRIGHT", "Bank Right"),
    ("BARRELROLL", "Barrel Roll"),
    ("BOOST", "Boost"),
    ("BULLSEYEARC", "Bullseye Arc"),
    ("CALCULATE", "Calculate"),
    ("CANNON", "Cannon"),
    ("CARGO", "Cargo"),
    ("CHARGE", "Charge"),
    ("CLOAK", "Cloak"),
    ("COMMAND", "Command"),
    ("CONFIG", "Configuration"),
    ("CONFIGURATION", "Configuration"),
    ("COORDINATE", "Coordinate"),
    ("CREW", "Crew"),
    ("CRIT", "Critical Hit"),
    ("DEPLETE", "Deplete"),
    ("DEVICE", "Device"),
    ("DOUBLETURRETARC", "Double Turret Arc"),
    ("ENERGY", "Energy"),
    ("EVADE", "Evade"),
    ("FOCUS", "Focus"),
    ("FORCE", "Force"),
    ("FORCECHARGE", "Force"),
    ("FORCEPOWER", "Force Power"),
    ("FRONTARC", "Front Arc"),
    ("FULLFRONTARC", "Full Front Arc"),
    ("FULLREARARC", "Full Rear Arc"),
    ("FUSE", "Fuse"),
    ("GUNNER", "Gunner"),
    ("HARDPOINT", "Hardpoint"),
    ("HIT", "Hit"),
    ("HULL", "Hull"),
    ("ILLICIT", "Illicit"),
    ("ION", "Ion"),
    ("JAM", "Jam"),
    ("KTURN", "Koiogran Turn"),
    ("LEFTARC", "Left Arc"),
    ("LOCK", "Lock"),
    ("MISSILE", "Missile"),
    ("MISSIONPOINT", "Mission Point"),
    ("MODIFICATION", "Modification"),
    ("NEGATIVERECURRING", "Negative Recurring"),
    ("RANGEBONUS", "Range Bonus"),
    ("REARARC", "Rear Arc"),
    ("RECURRING", "Recurring"),
    ("REINFORCE", "Reinforce"),
    ("RELOAD", "Reload"),
    ("REVERSEBANKLEFT", "Reverse Bank Left"),
    ("REVERSEBANKRIGHT", "Reverse Bank Right"),
    ("REVERSESTRAIGHT", "Reverse Straight"),
    ("RIGHTARC", "Right Arc"),
    ("ROTATEARC", "Rotate Arc"),
    ("SENSOR", "Sensor"),
    ("SHIELD", "Shield"),
    ("SINGLETURRETARC", "Single Turret Arc"),
    ("SLAM", "SLAM"),
    ("SLOOPLEFT", "Segnor's Loop Left"),
    ("SLOOPRIGHT", "Segnor's Loop Right"),
    ("STOP", "Stationary"),
    ("STRAIGHT", "Straight"),
    ("STRAIN", "Strain"),
    ("STRESS", "Stress"),
    ("TACTICALRELAY", "Tactical Relay"),
    ("TALENT", "Talent"),
    ("TEAM", "Team"),
    ("TECH", "Tech"),
    ("TITLE", "Title"),
    ("TORPEDO", "Torpedo"),
    ("TRACTOR", "Tractor"),
    ("TROLLLEFT", "Tallon Roll Left"),
    ("TROLLRIGHT", "Tallon Roll Right"),
    ("TURNLEFT", "Turn Left"),
    ("TURNRIGHT", "Turn Right"),
    ("TURRET", "Turret"),
];

fn icon(tag: &str) -> Option<&'static str> {
    ICONS
        .binary_search_by(|(k, _)| k.cmp(&tag))
        .ok()
        .map(|i| ICONS[i].1)
}

/// Tekst karty po oczyszczeniu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleanText {
    /// Zdolność (pole `ability` w paczce).
    pub ability: Option<String>,
    /// Tekst fabularny (pole `text` w paczce).
    pub flavor: Option<String>,
    /// Znaczniki `%…%`, których nie ma w `ICONS` (zostają w tekście bez zmian).
    pub unknown_tags: Vec<String>,
}

/// Usuwa znaczniki HTML; `<br>` i `<p>` zamienia na spację. `<i class="…font-X">` -> `[X]`.
fn strip_html(s: &str, unknown: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(j) = tail.find('>') else {
            out.push_str(tail);
            rest = "";
            break;
        };
        let tag = &tail[1..j];
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace())
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(k) = tag.find("xwing-miniatures-font-") {
            let font = tag[k + "xwing-miniatures-font-".len()..]
                .trim_end_matches(['"', '\'', ' '])
                .to_ascii_uppercase();
            // Strzałka akcji powiązanej (xwing-data2 nie ma na nią ikony).
            if font == "LINKED" {
                out.push('>');
            } else {
                match icon(&font) {
                    Some(n) => {
                        out.push('[');
                        out.push_str(n);
                        out.push(']');
                    }
                    None => unknown.push(format!("font-{}", font.to_ascii_lowercase())),
                }
            }
        } else if matches!(name.as_str(), "br" | "p") {
            out.push('\n');
        }
        rest = &tail[j + 1..];
    }
    out.push_str(rest);
    out
}

/// Zamienia `%TAG%` na `[Nazwa]`.
fn replace_tags(s: &str, unknown: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        let end = tail.find('%');
        let tag = end.map(|e| &tail[..e]);
        match tag {
            Some(t)
                if !t.is_empty()
                    && t.bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') =>
            {
                if t == "LINEBREAK" {
                    out.push('\n');
                } else if let Some(n) = icon(t) {
                    out.push('[');
                    out.push_str(n);
                    out.push(']');
                } else {
                    unknown.push(t.to_string());
                    out.push('%');
                    out.push_str(t);
                    out.push('%');
                }
                rest = &tail[t.len() + 1..];
            }
            _ => {
                out.push('%');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Spacje w linii zwinięte do jednej, puste linie usunięte, akapity rozdzielone `\n`.
fn collapse(s: &str) -> Option<String> {
    let t = s
        .split('\n')
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    (!t.is_empty()).then_some(t)
}

/// Wyjmuje segmenty `<i …>…</i>`: fabularne (`flavor_text`) i uwagi (Errata/Note).
fn split_italics(s: &str) -> (String, Vec<String>) {
    let mut main = String::with_capacity(s.len());
    let mut flavor = Vec::new();
    let mut rest = s;
    while let Some(i) = rest.find("<i") {
        let tail = &rest[i..];
        let Some(gt) = tail.find('>') else {
            break;
        };
        let open = &tail[..=gt];
        let is_tag = open.len() == 3 || open.as_bytes().get(2).is_some_and(|b| *b == b' ');
        if !is_tag || open.contains("xwing-miniatures-font") {
            main.push_str(&rest[..i + gt + 1]);
            rest = &tail[gt + 1..];
            continue;
        }
        let body_start = gt + 1;
        // Bez `</i>` (YASB tak zapisuje część uwag "Errata"): segment do końca tekstu.
        let (close, close_len) = match tail[body_start..].find("</i>") {
            Some(c) => (c, 4),
            None => (tail.len() - body_start, 0),
        };
        let body = &tail[body_start..body_start + close];
        main.push_str(&rest[..i]);
        let plain: String = strip_html(body, &mut Vec::new());
        let plain_t = plain.trim_start();
        if open.contains("flavor_text") {
            flavor.push(body.to_string());
        } else if plain_t.starts_with("Errata") || plain_t.starts_with("Note") {
            // Uwaga redakcji YASB: pomijana.
        } else {
            main.push_str(body);
        }
        rest = &tail[body_start + close + close_len..];
    }
    main.push_str(rest);
    (main, flavor)
}

/// Oczyszcza tekst karty YASB.
pub fn clean(raw: &str) -> CleanText {
    let mut unknown = Vec::new();
    let (main, flavor) = split_italics(raw);
    let fix = |s: &str, unknown: &mut Vec<String>| {
        let s = replace_tags(s, unknown);
        collapse(&strip_html(&s, unknown))
    };
    let ability = fix(&main, &mut unknown);
    let flavor = fix(&flavor.join(" "), &mut unknown);
    unknown.sort();
    unknown.dedup();
    CleanText {
        ability,
        flavor,
        unknown_tags: unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_sorted_for_binary_search() {
        assert!(ICONS.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn tags_html_and_linebreaks() {
        let c = clean(
            "<strong>Setup:</strong> spend 1 %FORCE% and 1 %CHARGE%.%LINEBREAK%Roll %CRIT% in your %FRONTARC%.<br>Use [%BANKLEFT%, %STRAIGHT%] template.",
        );
        assert_eq!(
            c.ability.as_deref(),
            Some(
                "Setup: spend 1 [Force] and 1 [Charge].\nRoll [Critical Hit] in your [Front Arc].\nUse [[Bank Left], [Straight]] template."
            )
        );
        assert_eq!(c.flavor, None);
        assert!(c.unknown_tags.is_empty());
    }

    #[test]
    fn flavor_errata_and_unknown() {
        let c = clean("<i class = flavor_text>The ship is fast.</i> ");
        assert_eq!(c.ability, None);
        assert_eq!(c.flavor.as_deref(), Some("The ship is fast."));
        let c = clean(
            "After you defend, gain 1 %NEWTHING%. %LINEBREAK% <i>Errata (since rules reference 1.1.0): Replaced \"x\")</i>",
        );
        assert_eq!(
            c.ability.as_deref(),
            Some("After you defend, gain 1 %NEWTHING%.")
        );
        assert_eq!(c.unknown_tags, ["NEWTHING"]);
        let c = clean(
            "<strong>Closed: </strong><i>%BOOST%, %FOCUS% <i class=\"xwing-miniatures-font xwing-miniatures-font-linked\"></i> <r>%BOOST%</r></i>%LINEBREAK% Roll.",
        );
        assert_eq!(
            c.ability.as_deref(),
            Some("Closed: [Boost], [Focus] > [Boost]\nRoll.")
        );
        assert!(c.unknown_tags.is_empty());
        let c = clean("Roll 1 die.  <br><i>Errata (since rules reference 1.2.0): Added x");
        assert_eq!(c.ability.as_deref(), Some("Roll 1 die."));
        let c = clean("You <i>must</i> roll. 50% chance");
        assert_eq!(c.ability.as_deref(), Some("You must roll. 50% chance"));
        assert_eq!(clean("  ").ability, None);
        assert_eq!(clean("").ability, None);
    }
}
