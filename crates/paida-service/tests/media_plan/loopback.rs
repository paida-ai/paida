//! Transport checks for the shared media-plan, linked-prompt and video fixtures.
use super::support::{MockServer, spawn_mock};
use std::{
    io::{Read, Write},
    net::{Shutdown, TcpStream},
    sync::mpsc,
    time::Duration,
};

fn connect(server: &MockServer) -> TcpStream {
    let stream = TcpStream::connect(server.url.strip_prefix("http://").unwrap()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream
}

const START: &[u8] = b"POST /fixture HTTP/1.1\r\nHost: localhost\r\nContent-Length: 7\r\n\r\n123";

#[test]
fn mock_waits_for_the_rest_of_a_split_post() {
    let server = spawn_mock(|method, path, body| {
        assert_eq!((method, path), ("POST", "/fixture"));
        (200, "text/plain", body.to_vec())
    });
    let mut stream = connect(&server);
    stream.write_all(START).unwrap();
    // Give accept() a turn before the remaining bytes reach the socket.
    std::thread::sleep(Duration::from_millis(80));
    stream.write_all(b"4567").unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    assert_eq!(reply.split_once("\r\n\r\n").unwrap().1, "1234567");
}

#[test]
fn mock_does_not_submit_truncated_requests() {
    let (sent, received) = mpsc::channel();
    let server = spawn_mock(move |_, _, body| {
        sent.send(body.to_vec()).unwrap();
        (200, "text/plain", vec![])
    });
    let mut stream = connect(&server);
    stream.write_all(START).unwrap();
    stream.shutdown(Shutdown::Write).unwrap();
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).unwrap();
    assert!(reply.is_empty());
    assert!(received.try_recv().is_err());
}
