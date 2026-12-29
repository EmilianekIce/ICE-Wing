//! Wyłącznie wysyłka klikniętego zgłoszenia. Po utracie odpowiedzi nie ponawiamy
//! POST w tle, bo wpis mógł już trafić na publiczną listę.

use std::sync::mpsc::{self, Receiver};

const API: &str = "https://icewing.net/api/bugs";
const TIMEOUT_MS: u32 = 15_000;
pub(super) const UNCONFIRMED: &str =
    "Could not confirm publication. Check the list before trying again.";
pub(super) type Publication = Result<u64, &'static str>;

fn check_status(status: u16) -> Result<(), &'static str> {
    match status {
        201 => Ok(()),
        400 | 413 | 422 => Err("Check the title and description before trying again."),
        409 => Err("This report is already on the list."),
        429 => Err("Too many reports. Please wait and try again later."),
        _ => Err(UNCONFIRMED),
    }
}

fn receipt(text: &str) -> Publication {
    #[derive(serde::Deserialize)]
    struct Receipt {
        id: std::num::NonZeroU64,
    }
    serde_json::from_str::<Receipt>(text)
        .map(|report| report.id.get())
        .map_err(|_| UNCONFIRMED)
}

pub(super) fn publish(body: String) -> Receiver<Publication> {
    let (tx, rx) = mpsc::channel();
    #[cfg(not(target_arch = "wasm32"))]
    // Gdy system nie utworzy wątku, UI dostanie Disconnected.
    let _ = std::thread::Builder::new()
        .name("icewing-report".into())
        .spawn(move || {
            let _ = tx.send(post(&body));
        });
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(async move {
        let _ = tx.send(post(&body).await);
    });
    rx
}

#[cfg(not(target_arch = "wasm32"))]
fn post(body: &str) -> Publication {
    use std::time::Duration;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_millis(TIMEOUT_MS.into())))
        .build()
        .into();
    let response = agent
        .post(API)
        .header("Content-Type", "application/json")
        .send(body)
        .map_err(|_| UNCONFIRMED)?;
    check_status(response.status().as_u16())?;
    let text = response
        .into_body()
        .with_config()
        .limit(32 * 1024)
        .read_to_string()
        .map_err(|_| UNCONFIRMED)?;
    receipt(&text)
}

#[cfg(target_arch = "wasm32")]
async fn post(body: &str) -> Publication {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{
        AbortSignal, Headers, RequestCredentials, RequestInit, RequestRedirect, Response,
    };

    let window = web_sys::window().ok_or(UNCONFIRMED)?;
    let headers = Headers::new().map_err(|_| UNCONFIRMED)?;
    headers
        .set("Content-Type", "application/json")
        .map_err(|_| UNCONFIRMED)?;
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_credentials(RequestCredentials::Omit);
    init.set_referrer("");
    init.set_redirect(RequestRedirect::Error);
    init.set_signal(Some(&AbortSignal::timeout_with_u32(TIMEOUT_MS)));
    init.set_headers_headers(&headers);
    init.set_body_opt_str(Some(body));
    let response = JsFuture::from(window.fetch_with_str_and_init(API, &init))
        .await
        .and_then(|value| value.dyn_into::<Response>())
        .map_err(|_| UNCONFIRMED)?;
    check_status(response.status())?;
    let text = JsFuture::from(response.text().map_err(|_| UNCONFIRMED)?)
        .await
        .map_err(|_| UNCONFIRMED)?;
    receipt(&text.as_string().ok_or(UNCONFIRMED)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_created_report_with_a_positive_number_confirms_publication() {
        assert_eq!(check_status(201), Ok(()));
        for status in [200, 202, 301, 404, 503] {
            assert_eq!(check_status(status), Err(UNCONFIRMED));
        }
        for status in [400, 409, 429] {
            assert_ne!(check_status(status).unwrap_err(), UNCONFIRMED);
        }
        assert_eq!(receipt(r#"{"id":42,"title":"Test"}"#), Ok(42));
        for body in ["", "<html>", "{}", r#"{"id":0}"#, r#"{"id":"invalid"}"#] {
            assert_eq!(receipt(body), Err(UNCONFIRMED));
        }
    }
}
