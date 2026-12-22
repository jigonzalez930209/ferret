//! WS-Discovery: the Windows computers (and NAS with `wsdd`) of the local network, which
//! do not announce themselves over mDNS.
//!
//! A question goes to everyone on the network and each computer answers with the address
//! where it tells its name. Anyone can answer anything: only the computer that answers is
//! asked for its name, and little is read of what it says.
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use crate::remote::{Discovered, Protocol};

const EVERYONE: &str = "239.255.255.250:3702";
/// Computers asked for their name in one search.
const MOST: usize = 64;
const LONGEST: u64 = 64 * 1024;

/// Computers that share folders, waiting at most `timeout`.
pub fn discover(timeout: Duration) -> Vec<Discovered> {
    ask(EVERYONE, timeout)
}

fn ask(everyone: &str, timeout: Duration) -> Vec<Discovered> {
    let started = Instant::now();
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else {
        return Vec::new();
    };
    let question = probe(&new_id());
    if socket.send_to(question.as_bytes(), everyone).is_err() {
        return Vec::new();
    }
    // The network can lose one.
    let _ = socket.send_to(question.as_bytes(), everyone);
    let mut answers: Vec<Endpoint> = Vec::new();
    let mut buffer = vec![0; 32 * 1024];
    // Half of the time to hear who is there, the rest to ask their names.
    while let Some(left) = (timeout / 2).checked_sub(started.elapsed()).filter(|d| !d.is_zero()) {
        if socket.set_read_timeout(Some(left)).is_err() {
            break;
        }
        let Ok((n, from)) = socket.recv_from(&mut buffer) else {
            break;
        };
        let text = String::from_utf8_lossy(buffer.get(..n).unwrap_or_default());
        if let Some(found) = endpoint(&text, from.ip())
            && !answers.iter().any(|a| a.address == found.address)
        {
            answers.push(found);
        }
        if answers.len() >= MOST {
            break;
        }
    }
    let left = timeout
        .saturating_sub(started.elapsed())
        .max(Duration::from_millis(300));
    let asking: Vec<_> = answers
        .into_iter()
        .map(|a| std::thread::spawn(move || (a.address.ip(), name_of(&a, left))))
        .collect();
    asking
        .into_iter()
        .filter_map(|t| t.join().ok())
        .filter_map(|(ip, name)| {
            Some(Discovered {
                name: name?,
                protocol: Protocol::Smb,
                host: ip.to_string(),
                port: Protocol::Smb.default_port(),
            })
        })
        .collect()
}

/// Where a computer tells about itself.
struct Endpoint {
    address: SocketAddr,
    path: String,
    /// Its identity (`urn:uuid:…`).
    id: String,
}

/// An identity that is only used to tell one question from another.
fn new_id() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let seed = format!("{}|{}", now.as_nanos(), std::process::id());
    let h = blake3::hash(seed.as_bytes()).to_hex().to_string();
    let part = |a: usize, b: usize| h.get(a..b).unwrap_or_default().to_owned();
    format!(
        "urn:uuid:{}-{}-4{}-a{}-{}",
        part(0, 8),
        part(8, 12),
        part(12, 15),
        part(15, 18),
        part(18, 30)
    )
}

const SOAP: &str = r#"<?xml version="1.0" encoding="utf-8"?><soap:Envelope xmlns:soap="http://www.w3.org/2003/05/soap-envelope" xmlns:wsa="http://schemas.xmlsoap.org/ws/2004/08/addressing" xmlns:wsd="http://schemas.xmlsoap.org/ws/2005/04/discovery" xmlns:wsdp="http://schemas.xmlsoap.org/ws/2006/02/devprof">"#;

fn probe(id: &str) -> String {
    format!(
        "{SOAP}<soap:Header><wsa:To>urn:schemas-xmlsoap-org:ws:2005:04:discovery</wsa:To><wsa:Action>http://schemas.xmlsoap.org/ws/2005/04/discovery/Probe</wsa:Action><wsa:MessageID>{id}</wsa:MessageID></soap:Header><soap:Body><wsd:Probe><wsd:Types>wsdp:Device</wsd:Types></wsd:Probe></soap:Body></soap:Envelope>"
    )
}

/// The text of the first element with this name, whatever its prefix.
fn element<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = xml;
    loop {
        let (_, after) = rest.split_once('<')?;
        let (tag, inside) = after.split_once('>')?;
        let tag = tag.split_whitespace().next().unwrap_or_default();
        if tag.rsplit(':').next() == Some(name) && !tag.starts_with('/') {
            return inside.split_once('<').map(|(text, _)| text.trim());
        }
        rest = inside;
    }
}

/// Reads an answer. The address has to be the one of who answers.
fn endpoint(xml: &str, from: IpAddr) -> Option<Endpoint> {
    // Printers and cameras answer too.
    if !element(xml, "Types")?.contains("Computer") {
        return None;
    }
    let id = element(xml, "Address").filter(|a| a.starts_with("urn:uuid:"))?;
    if id.contains(['&', '"', '\'']) {
        return None;
    }
    element(xml, "XAddrs")?.split_whitespace().find_map(|url| {
        let (host, path) = url.strip_prefix("http://")?.split_once('/')?;
        let address: SocketAddr = match host.parse() {
            Ok(address) => address,
            Err(_) => SocketAddr::new(host.parse().ok()?, 80),
        };
        let clean = path.chars().all(|c| c.is_ascii_graphic());
        (address.ip() == from && clean).then(|| Endpoint {
            address,
            path: path.to_owned(),
            id: id.to_owned(),
        })
    })
}

/// Asks a computer for its name.
fn name_of(at: &Endpoint, timeout: Duration) -> Option<String> {
    let body = format!(
        "{SOAP}<soap:Header><wsa:To>{}</wsa:To><wsa:Action>http://schemas.xmlsoap.org/ws/2004/09/transfer/Get</wsa:Action><wsa:MessageID>{}</wsa:MessageID><wsa:ReplyTo><wsa:Address>http://schemas.xmlsoap.org/ws/2004/08/addressing/role/anonymous</wsa:Address></wsa:ReplyTo><wsa:From><wsa:Address>{}</wsa:Address></wsa:From></soap:Header><soap:Body/></soap:Envelope>",
        at.id,
        new_id(),
        new_id()
    );
    let mut stream = TcpStream::connect_timeout(&at.address, timeout).ok()?;
    stream.set_read_timeout(Some(timeout)).ok()?;
    stream.set_write_timeout(Some(timeout)).ok()?;
    let request = format!(
        "POST /{} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/soap+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        at.path,
        at.address,
        body.len()
    );
    stream.write_all(request.as_bytes()).ok()?;
    // A computer that answers byte by byte does not hold the search.
    let started = Instant::now();
    let mut answer = Vec::new();
    let mut buffer = [0; 4096];
    while (answer.len() as u64) < LONGEST && started.elapsed() < timeout {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => answer.extend_from_slice(buffer.get(..n).unwrap_or_default()),
        }
    }
    computer(&String::from_utf8_lossy(&answer))
}

/// `NAS/Workgroup:HOME` → `NAS`.
fn computer(xml: &str) -> Option<String> {
    let said = element(xml, "Computer")?;
    let name = said.split(['/', '\\']).next()?.trim();
    let name = name.replace("&amp;", "&");
    (!name.is_empty() && name.len() <= 64 && !name.chars().any(char::is_control)).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(url: &str, types: &str) -> String {
        format!(
            r#"<?xml version="1.0"?><soap:Envelope><soap:Header><wsa:Action>x</wsa:Action></soap:Header><soap:Body><wsd:ProbeMatches><wsd:ProbeMatch><wsa:EndpointReference><wsa:Address>urn:uuid:1-2</wsa:Address></wsa:EndpointReference><wsd:Types>{types}</wsd:Types><wsd:XAddrs>{url}</wsd:XAddrs></wsd:ProbeMatch></wsd:ProbeMatches></soap:Body></soap:Envelope>"#
        )
    }

    #[test]
    fn only_a_computer_that_speaks_for_itself_is_asked() {
        let me: IpAddr = "192.168.1.5".parse().unwrap();
        let pc = "wsdp:Device pub:Computer";
        let good = endpoint(&matches("http://192.168.1.5:5357/abc/", pc), me).unwrap();
        assert_eq!(good.address.to_string(), "192.168.1.5:5357");
        assert_eq!((good.path.as_str(), good.id.as_str()), ("abc/", "urn:uuid:1-2"));
        for (url, types) in [
            ("http://192.168.1.5:5357/abc/", "wsdp:Device wprt:PrintDeviceType"),
            ("http://10.0.0.1:80/admin", pc),
            ("https://192.168.1.5/abc", pc),
            ("http://192.168.1.5:5357/a\u{7f}b", pc),
            ("", pc),
        ] {
            assert!(endpoint(&matches(url, types), me).is_none(), "{url} {types}");
        }
        assert!(endpoint("<", me).is_none() && endpoint("", me).is_none());
    }

    #[test]
    fn names() {
        let said = |t: &str| computer(&format!("<a><pub:Computer>{t}</pub:Computer></a>"));
        assert_eq!(said("NAS/Workgroup:HOME").as_deref(), Some("NAS"));
        assert_eq!(said("PC\\Domain:WORK").as_deref(), Some("PC"));
        assert_eq!(said("/Workgroup:HOME"), None);
        assert_eq!(computer("<a><Computers>x</Computers></a>"), None);
    }

    #[test]
    fn finds_a_computer_that_answers() {
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (everyone, at) = (udp.local_addr().unwrap(), tcp.local_addr().unwrap());
        let computer = std::thread::spawn(move || {
            let mut buffer = [0; 8192];
            let (n, from) = udp.recv_from(&mut buffer).unwrap();
            assert!(String::from_utf8_lossy(&buffer[..n]).contains("discovery/Probe"));
            let answer = matches(&format!("http://{at}/me"), "wsdp:Device pub:Computer");
            udp.send_to(answer.as_bytes(), from).unwrap();
            let (mut s, _) = tcp.accept().unwrap();
            let mut asked = String::new();
            while !asked.ends_with("Envelope>") {
                let n = s.read(&mut buffer).unwrap();
                assert!(n > 0, "{asked}");
                asked.push_str(&String::from_utf8_lossy(&buffer[..n]));
            }
            assert!(asked.starts_with("POST /me HTTP/1.1\r\n") && asked.contains("transfer/Get"));
            s.write_all(b"HTTP/1.1 200 OK\r\n\r\n<x><pub:Computer>DESKTOP/Workgroup:HOME</pub:Computer></x>")
                .unwrap();
        });
        let found = ask(&everyone.to_string(), Duration::from_secs(2));
        computer.join().unwrap();
        let expected = Discovered {
            name: "DESKTOP".into(),
            protocol: Protocol::Smb,
            host: "127.0.0.1".into(),
            port: 445,
        };
        assert_eq!(found, [expected]);
    }
}
