#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

pub fn serve_json(
    status: &'static str,
    response_body: impl AsRef<[u8]>,
) -> (String, Receiver<String>) {
    serve(status, "application/json", response_body)
}

pub fn serve(
    status: &'static str,
    content_type: &'static str,
    response_body: impl AsRef<[u8]>,
) -> (String, Receiver<String>) {
    serve_with_headers(status, content_type, &[], response_body)
}

pub fn serve_with_headers(
    status: &'static str,
    content_type: &'static str,
    headers: &'static [(&'static str, &'static str)],
    response_body: impl AsRef<[u8]>,
) -> (String, Receiver<String>) {
    let body = response_body.as_ref().to_owned();
    serve_with_length(status, content_type, headers, body.len(), move |stream| {
        stream.write_all(&body).expect("write response body");
    })
}

/// The second part is withheld until the caller has observed the first.
pub fn serve_in_parts(
    content_type: &'static str,
    first: &'static [u8],
    second: &'static [u8],
) -> (String, Receiver<String>, mpsc::Sender<()>) {
    let (resume, paused) = mpsc::channel();
    let (url, requests) = serve_with_length(
        "200 OK",
        content_type,
        &[],
        first.len() + second.len(),
        move |stream| {
            stream.write_all(first).expect("write first part");
            paused
                .recv_timeout(Duration::from_secs(5))
                .expect("client read first part");
            stream.write_all(second).expect("write second part");
        },
    );
    (url, requests, resume)
}

/// Sends a partial body and closes the connection before Content-Length is met.
pub fn serve_truncated(
    status: &'static str,
    content_type: &'static str,
) -> (String, Receiver<String>) {
    serve_with_length(status, content_type, &[], 4, |stream| {
        stream.write_all(b"{}").expect("write truncated body");
    })
}

fn serve_with_length(
    status: &'static str,
    content_type: &'static str,
    headers: &'static [(&'static str, &'static str)],
    content_length: usize,
    write_body: impl FnOnce(&mut TcpStream) + Send + 'static,
) -> (String, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
    let address = listener.local_addr().expect("test server address");
    let (sender, receiver) = mpsc::channel();

    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept request");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("set read timeout");
        let request = read_request(&mut stream);
        sender
            .send(String::from_utf8(request).expect("UTF-8 request"))
            .expect("send captured request");
        write!(
            stream,
            "HTTP/1.1 {status}\r\ncontent-type: {content_type}\r\ncontent-length: {content_length}\r\nconnection: close\r\n"
        )
        .expect("write response headers");
        for (name, value) in headers {
            write!(stream, "{name}: {value}\r\n").expect("write response header");
        }
        stream.write_all(b"\r\n").expect("finish response headers");
        write_body(&mut stream);
    });

    (format!("http://{address}"), receiver)
}

fn read_request(stream: &mut TcpStream) -> Vec<u8> {
    let mut request = Vec::new();
    let mut buffer = [0; 1024];

    loop {
        let read = stream.read(&mut buffer).expect("read request");
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);

        let Some(header_end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") else {
            continue;
        };
        let headers = std::str::from_utf8(&request[..header_end]).expect("UTF-8 headers");
        let content_length = headers
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
            .and_then(|(_, value)| value.trim().parse::<usize>().ok())
            .unwrap_or(0);
        if request.len() >= header_end + 4 + content_length {
            break;
        }
    }

    request
}

/// Check each endpoint's diagnostics with a body that would also appear in
/// serde's type error. Only JSON endpoints retain a body on decode failure.
#[macro_export]
macro_rules! test_error_redaction {
    ($error:ident $(, $decode:ident)?) => {
        #[test]
        fn redacts_response_diagnostics() {
            const BODY: &str = r#""private-response-value""#;
            let error = $error::Response {
                status: reqwest::StatusCode::FORBIDDEN,
                body: BODY.into(),
            };
            $crate::assert_redacted(&error, "private-response-value");
            assert!(format!("{error:?}").contains("403"));

            $(
                let error = $error::$decode {
                    source: serde_json::from_str::<u64>(BODY).expect_err("expected a number"),
                    body: BODY.into(),
                };
                $crate::assert_redacted(&error, "private-response-value");
                assert_eq!(error.raw_body(), Some(BODY));
                assert!(std::error::Error::source(&error).is_some());
            )?
        }
    };
}

pub fn assert_redacted(error: &impl std::error::Error, sensitive: &str) {
    assert!(!error.to_string().contains(sensitive));
    assert!(!format!("{error:?}").contains(sensitive));
    assert!(!format!("{error:#?}").contains(sensitive));
}
