//! Saladin relay server (TCP host/join lockstep). Clients join a lobby; the
//! first client hosts and starts the match; then the relay rebroadcasts each
//! tick's complete command batch. Usage: `saladin-server [addr]`
//! (default `127.0.0.1:5000`).

fn main() -> std::io::Result<()> {
    let addr = std::env::args().nth(1).unwrap_or_else(|| "127.0.0.1:5000".into());
    saladin_protocol::run_relay(&addr)
}
