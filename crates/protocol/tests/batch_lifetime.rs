use saladin_protocol::net_msg::{Msg, encode};
use saladin_protocol::{JoinIntent, PlayerCommand, TcpTransport, Transport, WsTransport};
use std::io::Write;
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn messages() -> [Msg; 2] {
    [
        Msg::Batch { tick: 4, entries: vec![(1, vec![PlayerCommand::AutoGather { player_id: 1 }])] },
        Msg::Batch { tick: 5, entries: vec![(1, vec![PlayerCommand::Stop { player_id: 1, units: vec![10] }])] },
    ]
}

fn await_batch(transport: &mut dyn Transport, tick: u64) -> Vec<(u64, Vec<PlayerCommand>)> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(batch) = transport.batch(tick) { return batch; }
        assert!(Instant::now() < deadline, "batch {tick} never arrived");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn consumed_history_is_released(transport: &mut dyn Transport) {
    let first = await_batch(transport, 4);
    assert!(matches!(&first[0].1[..], [PlayerCommand::AutoGather { player_id: 1 }]));
    assert!(transport.batch(4).is_none(), "a consumed batch remained cached");
    let next = await_batch(transport, 5);
    assert!(matches!(&next[0].1[..], [PlayerCommand::Stop { player_id: 1, units }] if units == &[10]));
    assert!(transport.batch(5).is_none());
}

#[test]
fn tcp_consumes_old_batches_without_discarding_future_orders() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (done, waiting) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        for message in messages() {
            let bytes = encode(&message);
            socket.write_all(&(bytes.len() as u32).to_le_bytes()).unwrap();
            socket.write_all(&bytes).unwrap();
        }
        let _ = waiting.recv();
    });
    let mut transport = TcpTransport::connect(&addr, "Salama", JoinIntent::Direct).unwrap();
    consumed_history_is_released(&mut transport);
    done.send(()).unwrap(); server.join().unwrap();
}

#[test]
fn websocket_consumes_old_batches_without_discarding_future_orders() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (done, waiting) = mpsc::channel();
    let server = std::thread::spawn(move || {
        let (socket, _) = listener.accept().unwrap();
        let mut websocket = tungstenite::accept(socket).unwrap();
        for message in messages() {
            websocket.send(tungstenite::Message::Binary(encode(&message).into())).unwrap();
        }
        let _ = waiting.recv();
    });
    let mut transport = WsTransport::connect(&addr, "Salama", JoinIntent::Direct).unwrap();
    consumed_history_is_released(&mut transport);
    done.send(()).unwrap(); server.join().unwrap();
}
