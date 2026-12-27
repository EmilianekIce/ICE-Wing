//! Ticket: tekst do wklejenia, z którego gość odczytuje adres hosta.
//!
//! Format: `icewing1` + base32 (RFC 4648, bez dopełnienia, małe litery) z
//! `postcard(TicketWire)`. Wielkość liter i białe znaki przy wczytywaniu nie mają znaczenia.

use std::fmt;
use std::str::FromStr;

use data_encoding::BASE32_NOPAD;
use iroh::EndpointAddr;
use serde::{Deserialize, Serialize};

/// Prefiks tekstowy ticketu; cyfra to wersja formatu ticketu.
pub const TICKET_PREFIX: &str = "icewing1";

/// Adres hosta do połączenia.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ticket {
    pub addr: EndpointAddr,
}

/// Postać binarna ticketu w wersji 1. Pola dopisywać tylko z nową wersją prefiksu.
#[derive(Serialize, Deserialize)]
struct TicketWire {
    addr: EndpointAddr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TicketParseError(String);

impl fmt::Display for TicketParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "zły ticket: {}", self.0)
    }
}

impl std::error::Error for TicketParseError {}

impl Ticket {
    pub fn new(addr: EndpointAddr) -> Self {
        Self { addr }
    }
}

impl fmt::Display for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let bytes = postcard::to_stdvec(&TicketWire {
            addr: self.addr.clone(),
        })
        .map_err(|_| fmt::Error)?;
        let body = BASE32_NOPAD.encode(&bytes).to_ascii_lowercase();
        write!(f, "{TICKET_PREFIX}{body}")
    }
}

impl FromStr for Ticket {
    type Err = TicketParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let cleaned: String = s
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        let body = cleaned
            .strip_prefix(TICKET_PREFIX)
            .ok_or_else(|| TicketParseError(format!("brak prefiksu `{TICKET_PREFIX}`")))?;
        let bytes = BASE32_NOPAD
            .decode(body.to_ascii_uppercase().as_bytes())
            .map_err(|e| TicketParseError(e.to_string()))?;
        let wire: TicketWire =
            postcard::from_bytes(&bytes).map_err(|e| TicketParseError(e.to_string()))?;
        Ok(Ticket { addr: wire.addr })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::{RelayUrl, SecretKey};
    use std::net::SocketAddr;

    #[test]
    fn roundtrip() {
        let id = SecretKey::from_bytes(&[7u8; 32]).public();
        let relay: RelayUrl = "https://relay.example.org".parse().unwrap();
        let ip: SocketAddr = "127.0.0.1:4433".parse().unwrap();
        let t = Ticket::new(EndpointAddr::new(id).with_relay_url(relay).with_ip_addr(ip));
        let s = t.to_string();
        assert!(s.starts_with(TICKET_PREFIX));
        assert_eq!(s.parse::<Ticket>().unwrap(), t);
        // Wklejone z przełamaniem linii i wielkimi literami.
        let messy = format!("  {}\n{} ", s[..20].to_uppercase(), &s[20..]);
        assert_eq!(messy.parse::<Ticket>().unwrap(), t);
    }

    #[test]
    fn rejects_garbage() {
        assert!("".parse::<Ticket>().is_err());
        assert!("icewing1".parse::<Ticket>().is_err());
        assert!("icewing1!!!".parse::<Ticket>().is_err());
        assert!("endpointabc".parse::<Ticket>().is_err());
    }
}
