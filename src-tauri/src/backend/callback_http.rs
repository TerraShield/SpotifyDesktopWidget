use std::{
    io::{self, BufRead, BufReader, Read},
    net::TcpStream,
    time::{Duration, Instant},
};

const READ_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_REQUEST_LINE_BYTES: usize = 8 * 1024;
const MAX_HEADER_LINE_BYTES: usize = 8 * 1024;
const MAX_HEADER_BYTES: usize = 16 * 1024;

/// Reads one bounded HTTP/1.x request within a strict total deadline.
pub fn read_request(stream: &mut TcpStream) -> io::Result<Option<String>> {
    stream.set_write_timeout(Some(READ_TIMEOUT))?;

    let cloned = stream.try_clone()?;
    let reader = DeadlineReader {
        stream: cloned,
        deadline: Instant::now() + READ_TIMEOUT,
    };

    let mut reader = BufReader::new(reader);
    read_http_request(&mut reader)
}

/// Wraps a TCP stream with an absolute read deadline.
struct DeadlineReader {
    stream: TcpStream,
    deadline: Instant,
}

impl Read for DeadlineReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let remaining = self
            .deadline
            .saturating_duration_since(Instant::now());

        if remaining.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "HTTP callback read deadline exceeded",
            ));
        }

        self.stream.set_read_timeout(Some(remaining))?;
        self.stream.read(buffer)
    }
}

fn read_http_request<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    let Some(request_line) = read_bounded_line(reader, MAX_REQUEST_LINE_BYTES)? else {
        return Ok(None);
    };
    if !request_line.ends_with(b"\r\n") {
        return Err(invalid_data("HTTP request line must end with CRLF"));
    }

    let request_line = String::from_utf8(request_line[..request_line.len() - 2].to_vec())
        .map_err(|_| invalid_data("HTTP request line is not valid UTF-8"))?;

    let mut header_bytes = 0usize;
    loop {
        let Some(header) = read_bounded_line(reader, MAX_HEADER_LINE_BYTES)? else {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "HTTP headers ended before the header terminator",
            ));
        };

        header_bytes = header_bytes
            .checked_add(header.len())
            .filter(|total| *total <= MAX_HEADER_BYTES)
            .ok_or_else(|| invalid_data("HTTP headers exceed the configured size limit"))?;

        if header == b"\r\n" {
            return Ok(Some(request_line));
        }

        if !header.ends_with(b"\r\n") || !header[..header.len() - 2].contains(&b':') {
            return Err(invalid_data("Malformed HTTP header"));
        }
    }
}

fn read_bounded_line<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();

    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if line.is_empty() {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "HTTP line was not terminated",
            ));
        }

        let newline = available.iter().position(|byte| *byte == b'\n');
        let take_len = newline.map_or(available.len(), |index| index + 1);
        if line.len().saturating_add(take_len) > max_bytes {
            return Err(invalid_data("HTTP line exceeds the configured size limit"));
        }

        line.extend_from_slice(&available[..take_len]);
        reader.consume(take_len);

        if newline.is_some() {
            return Ok(Some(line));
        }
    }
}

fn invalid_data(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Cursor, Write},
        net::{TcpListener, TcpStream},
        thread,
        time::Instant,
    };

    #[test]
    fn accepts_a_complete_http_callback_request() {
        let request = b"GET /callback?code=abc&state=xyz HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
        let result = read_http_request(&mut Cursor::new(request)).unwrap();

        assert_eq!(
            result.as_deref(),
            Some("GET /callback?code=abc&state=xyz HTTP/1.1")
        );
    }

    #[test]
    fn rejects_an_oversized_request_line() {
        let request = format!(
            "GET /{} HTTP/1.1\r\n\r\n",
            "a".repeat(MAX_REQUEST_LINE_BYTES)
        );
        let error = read_http_request(&mut Cursor::new(request.as_bytes())).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn rejects_an_oversized_header_block() {
        let header_value = "a".repeat(6 * 1024);
        let request = format!(
            "GET /callback?code=a&state=b HTTP/1.1\r\nX-One: {header_value}\r\nX-Two: {header_value}\r\nX-Three: {header_value}\r\n\r\n"
        );
        let error = read_http_request(&mut Cursor::new(request.as_bytes())).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn rejects_an_incomplete_request_line() {
        let error = read_http_request(&mut Cursor::new(b"GET /callback?code=abc")).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn rejects_a_slow_request_that_exceeds_the_total_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();

        let client = thread::spawn(move || {
            let mut stream = TcpStream::connect(address).unwrap();

            let _ = stream.write_all(b"GET /callback?code=a&state=b HTTP/1.1\\r\\n");
            thread::sleep(Duration::from_millis(100));

            let _ = stream.write_all(b"Host: ");
            thread::sleep(Duration::from_millis(100));

            let _ = stream.write_all(b"127.0.0.1");
            thread::sleep(Duration::from_millis(100));

            let _ = stream.write_all(b"\\r\\n\\r\\n");
        });

        let (stream, _) = listener.accept().unwrap();

        let reader = DeadlineReader {
            stream,
            deadline: Instant::now() + Duration::from_millis(250),
        };

        let start = Instant::now();
        let result = read_http_request(&mut BufReader::new(reader));

        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_millis(600));

        client.join().unwrap();
    }

    #[test]
    fn rejects_incomplete_headers() {
        let error = read_http_request(&mut Cursor::new(
            b"GET /callback?code=abc&state=xyz HTTP/1.1\r\nHost: 127.0.0.1\r\n",
        ))
        .unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }
}
