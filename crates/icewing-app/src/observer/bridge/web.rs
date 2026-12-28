//! Same-origin tab transport. The bridge only accepts public updates and
//! sanitized history, never session state, raw actions or private sidecars.
use super::{LiveUpdate, Packet, read_initial, read_live, write_initial, write_packet};
use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::TryRecvError;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_name = icewingWatch)]
    pub(super) fn watch(mode: &str, full_hd: bool) -> bool;
    #[wasm_bindgen(js_name = icewingWatching)]
    pub(super) fn watching() -> bool;
    #[wasm_bindgen(js_name = icewingCloseWatch)]
    pub(super) fn close();
    #[wasm_bindgen(catch, js_name = icewingSendFrame)]
    fn send_frame(bytes: &[u8]) -> Result<(), JsValue>;
    #[wasm_bindgen(js_name = icewingReadFrame)]
    fn read_frame() -> Option<Vec<u8>>;
    #[wasm_bindgen(js_name = icewingObserverError)]
    pub(in crate::observer) fn observer_error(message: &str);
}

const HISTORY: u8 = 0;
const LIVE: u8 = 1;

fn post(bytes: &[u8]) -> io::Result<()> {
    send_frame(bytes).map_err(|_| io::Error::other("Observer tab is unavailable"))
}

pub(super) fn history(frames: &VecDeque<Packet>) -> io::Result<()> {
    let mut bytes = vec![HISTORY];
    write_initial(&mut bytes, frames)?;
    post(&bytes)
}

pub(super) fn send(update: LiveUpdate) -> io::Result<()> {
    let mut bytes = vec![LIVE];
    write_packet(&mut bytes, &update)?;
    post(&bytes)
}

pub(in crate::observer) fn next_update() -> Result<LiveUpdate, TryRecvError> {
    let bytes = read_frame().ok_or(TryRecvError::Empty)?;
    let (&tag, mut body) = bytes.split_first().ok_or(TryRecvError::Disconnected)?;
    let packet = match tag {
        HISTORY => read_initial(&mut body).map(LiveUpdate::Reset),
        LIVE => read_live(&mut body),
        _ => return Err(TryRecvError::Disconnected),
    };
    if !body.is_empty() {
        return Err(TryRecvError::Disconnected);
    }
    packet.map_err(|_| TryRecvError::Disconnected)
}
