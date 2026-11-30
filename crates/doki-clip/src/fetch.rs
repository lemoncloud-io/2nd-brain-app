//! 웹 주소 하나를 가져온다 — 자료 넣기(`service::add_url`)가 쓴다(Electron 판 `web-page.ts` 의 `fetchPage`).
//! 넘어가는 주소(3xx)는 직접 5번까지 따라가고, 응답이 30초 조용하면 끊고, 본문은 상한까지만 받는다.
//! 안쪽 주소(이 컴퓨터·사내망·링크 로컬)를 막을 때는 이름을 푼 주소를 연결 직전에 본다 — 미리 따로 풀어 보면 그 사이
//! DNS 답이 바뀔 수 있다(ureq 의 리졸버 자리에서 걸러 실제로 붙는 주소가 곧 본 주소다).
//! ui-hangul-ignore: 개발자 주석

use std::fmt;
use std::io::{self, Read};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use url::Url;

const MAX_REDIRECTS: usize = 5;
/// 이름 없는 요청을 거절하는 곳이 있다(옛 판 2026-10-14 실측: 헤더 없이는 ko.wikipedia.org 가 403)
const USER_AGENT: &str = "doki (desktop app; reads a page its user linked)";

#[derive(Debug, Clone, Copy)]
pub struct PageLimits {
    /// 응답이 이만큼 조용하면 끊는다
    pub silence: Duration,
    pub max_bytes: u64,
    /// 가지 않을 주소 — 주면 IP 로 적은 주소·이름을 푼 주소를 넘어간 곳마다 본다. 안쪽만 막으려면 `is_inside`
    pub refuse: Option<fn(IpAddr) -> bool>,
    /// 시작 주소의 호스트(이름·포트 그대로)만은 `refuse` 를 건너뛴다 — 사용자가 사내 주소를 직접 넣은 자료 넣기.
    /// 넘어간 다른 호스트는 늘 본다(시작이 안쪽이어도 다른 안쪽 주소로 튀지 못하게)
    pub trust_start: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageFailure {
    Silent,
    Redirects,
    TooBig,
    Timeout,
    Inside,
    Unreachable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Fetched {
        status: u16,
        /// `text/html` 처럼 매개변수 없이, 소문자
        content_type: String,
        /// Content-Type 의 charset — 없으면 None
        charset: Option<String>,
        body: Vec<u8>,
        /// 넘어간 끝 주소 — 상대 링크의 기준
        url: Url,
    },
    Failed {
        failure: PageFailure,
        /// 네트워크 오류 원문 — unreachable 일 때만
        detail: String,
    },
}

impl Page {
    fn failed(failure: PageFailure) -> Self {
        Self::Failed {
            failure,
            detail: String::new(),
        }
    }
}

/// IP 가 이 컴퓨터·사내망·링크 로컬·예약 대역인가(옛 판 `isInsideAddress` 와 같은 표)
pub fn is_inside(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => inside_v4(v4),
        IpAddr::V6(v6) => {
            // IPv4 를 IPv6 로 감싼 것(::ffff:127.0.0.1)은 안쪽 IPv4 로 본다
            if let Some(v4) = v6.to_ipv4_mapped() {
                return inside_v4(v4);
            }
            inside_v6(v6)
        }
    }
}

fn in_v4(ip: Ipv4Addr, prefix: [u8; 4], bits: u32) -> bool {
    let mask = if bits == 0 {
        0
    } else {
        u32::MAX << (32 - bits)
    };
    (u32::from(ip) & mask) == (u32::from(Ipv4Addr::from(prefix)) & mask)
}

fn inside_v4(ip: Ipv4Addr) -> bool {
    const BLOCKS: [([u8; 4], u32); 11] = [
        ([0, 0, 0, 0], 8),
        ([10, 0, 0, 0], 8),
        ([100, 64, 0, 0], 10),
        ([127, 0, 0, 0], 8),
        ([169, 254, 0, 0], 16),
        ([172, 16, 0, 0], 12),
        ([192, 0, 0, 0], 24),
        ([192, 168, 0, 0], 16),
        ([198, 18, 0, 0], 15),
        ([224, 0, 0, 0], 4),
        ([240, 0, 0, 0], 4),
    ];
    BLOCKS
        .iter()
        .any(|(prefix, bits)| in_v4(ip, *prefix, *bits))
}

fn in_v6(ip: Ipv6Addr, prefix: Ipv6Addr, bits: u32) -> bool {
    let mask = if bits == 0 {
        0
    } else {
        u128::MAX << (128 - bits)
    };
    (u128::from(ip) & mask) == (u128::from(prefix) & mask)
}

/// IPv4 를 품은 IPv6(::/96·NAT64·6to4)는 안에 든 IPv4 를 따로 풀지 않고 통째로 막는다
fn inside_v6(ip: Ipv6Addr) -> bool {
    let blocks: [(Ipv6Addr, u32); 7] = [
        (Ipv6Addr::UNSPECIFIED, 96),
        (Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, 0, 0), 96),
        (Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16),
        (Ipv6Addr::new(0xfc00, 0, 0, 0, 0, 0, 0, 0), 7),
        (Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), 10),
        (Ipv6Addr::new(0xfec0, 0, 0, 0, 0, 0, 0, 0), 10),
        (Ipv6Addr::new(0xff00, 0, 0, 0, 0, 0, 0, 0), 8),
    ];
    blocks
        .iter()
        .any(|(prefix, bits)| in_v6(ip, *prefix, *bits))
}

/// 거른 리졸버가 낸 오류 표식 — 오류 사슬에서 찾아 `inside` 로 돌린다
#[derive(Debug)]
struct Refused;

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("refused an address inside this computer or network")
    }
}

impl std::error::Error for Refused {}

#[derive(Debug)]
struct Guarded {
    refuse: Option<fn(IpAddr) -> bool>,
    /// 건너뛰는 호스트·포트 — `PageLimits::trust_start` 의 시작 주소
    trusted: Option<(String, u16)>,
}

impl Guarded {
    fn trusts(&self, host: &str, port: u16) -> bool {
        self.trusted
            .as_ref()
            .is_some_and(|(h, p)| *p == port && h.eq_ignore_ascii_case(host))
    }
}

impl Resolver for Guarded {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = DefaultResolver::default().resolve(uri, config, timeout)?;
        let trusted = uri.host().is_some_and(|host| {
            let port = uri
                .port_u16()
                .unwrap_or(if uri.scheme_str() == Some("https") {
                    443
                } else {
                    80
                });
            self.trusts(host.trim_start_matches('[').trim_end_matches(']'), port)
        });
        if let Some(refuse) = self.refuse
            && !trusted
            && found.iter().any(|a| refuse(a.ip()))
        {
            return Err(ureq::Error::Io(io::Error::other(Refused)));
        }
        Ok(found)
    }
}

fn refused(err: &ureq::Error) -> bool {
    match err {
        ureq::Error::Io(io) => io
            .get_ref()
            .is_some_and(|inner| inner.downcast_ref::<Refused>().is_some()),
        _ => false,
    }
}

/// 호스트·포트 — url 의 표기(IPv6 는 괄호 없이)
fn host_port(url: &Url) -> Option<(String, u16)> {
    let host = match url.host()? {
        url::Host::Domain(d) => d.to_string(),
        url::Host::Ipv4(v4) => v4.to_string(),
        url::Host::Ipv6(v6) => v6.to_string(),
    };
    Some((host, url.port_or_known_default()?))
}

fn agent(limits: &PageLimits, start: &Url) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        // 사용자 PC 의 프록시 환경 변수를 따르지 않는다 — 리졸버가 프록시 이름을 대신 거르게 되고, 옛 판도 쓰지 않았다
        .proxy(None)
        .timeout_connect(Some(limits.silence))
        .timeout_recv_response(Some(limits.silence))
        .timeout_per_read(Some(limits.silence))
        .user_agent(USER_AGENT)
        .build();
    ureq::Agent::with_parts(
        config,
        DefaultConnector::default(),
        Guarded {
            refuse: limits.refuse,
            trusted: limits.trust_start.then(|| host_port(start)).flatten(),
        },
    )
}

/// 주소가 IP 글자면 그 IP
fn literal_ip(url: &Url) -> Option<IpAddr> {
    match url.host() {
        Some(url::Host::Ipv4(v4)) => Some(IpAddr::V4(v4)),
        Some(url::Host::Ipv6(v6)) => Some(IpAddr::V6(v6)),
        _ => None,
    }
}

fn literal_inside(url: &Url, inside: fn(IpAddr) -> bool) -> bool {
    literal_ip(url).is_some_and(inside)
}

fn media_type(header: Option<&str>) -> (String, Option<String>) {
    let raw = header.unwrap_or("");
    let mut parts = raw.split(';');
    let kind = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    let charset = parts.find_map(|p| {
        let (key, value) = p.split_once('=')?;
        (key.trim().eq_ignore_ascii_case("charset"))
            .then(|| value.trim().trim_matches('"').to_string())
    });
    (kind, charset)
}

/// http(s) 주소 하나를 가져온다 — 던지지 않는다
pub fn fetch_page(url: &Url, limits: &PageLimits) -> Page {
    let agent = agent(limits, url);
    let trusted = limits.trust_start.then(|| host_port(url)).flatten();
    let mut at = url.clone();
    for hop in 0..=MAX_REDIRECTS {
        // IP 글자 주소는 리졸버 전에 본다(옛 판 `refuse(url.hostname)`)
        if let (Some(refuse), Some(ip)) = (limits.refuse, literal_ip(&at))
            && (trusted.is_none() || host_port(&at) != trusted)
            && refuse(ip)
        {
            return Page::failed(PageFailure::Inside);
        }
        let response = match agent.get(at.as_str()).call() {
            Ok(r) => r,
            Err(err) if refused(&err) => return Page::failed(PageFailure::Inside),
            Err(ureq::Error::Timeout(_)) => return Page::failed(PageFailure::Timeout),
            Err(err) => {
                return Page::Failed {
                    failure: PageFailure::Unreachable,
                    detail: err.to_string(),
                };
            }
        };
        let status = response.status().as_u16();
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        if matches!(status, 301 | 302 | 303 | 307 | 308)
            && let Some(location) = location
        {
            // 넘기는 응답의 본문은 받지 않는다 — 흘려 두면 크기·시간 상한 밖에서 계속 받는다
            drop(response);
            if hop >= MAX_REDIRECTS {
                return Page::failed(PageFailure::Redirects);
            }
            let Ok(next) = at.join(&location) else {
                return Page::Failed {
                    failure: PageFailure::Unreachable,
                    detail: "bad redirect".into(),
                };
            };
            // http(s) 밖으로 넘기는 응답은 따라가지 않는다
            if next.scheme() != "http" && next.scheme() != "https" {
                return Page::Failed {
                    failure: PageFailure::Unreachable,
                    detail: "bad redirect".into(),
                };
            }
            at = next;
            continue;
        }
        let (content_type, charset) = media_type(
            response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
        );
        let mut body = Vec::new();
        let read = response
            .into_body()
            .into_reader()
            .take(limits.max_bytes + 1)
            .read_to_end(&mut body);
        match read {
            Ok(_) if body.len() as u64 > limits.max_bytes => {
                return Page::failed(PageFailure::TooBig);
            }
            Ok(_) => {}
            Err(err) if err.kind() == io::ErrorKind::TimedOut => {
                return Page::failed(PageFailure::Timeout);
            }
            Err(err) => {
                return Page::Failed {
                    failure: PageFailure::Unreachable,
                    detail: err.to_string(),
                };
            }
        }
        return Page::Fetched {
            status,
            content_type,
            charset,
            body,
            url: at,
        };
    }
    Page::failed(PageFailure::Redirects)
}

/// 시작 주소가 안쪽인가 — IP 글자이거나 이름이 푼 주소가 모두 안쪽이다. 사용자가 사내 주소를 직접 넣은 자료 넣기는
/// 그 호스트만 읽게 둔다(`PageLimits::trust_start`) — 넘어간 다른 호스트는 안쪽이면 막는다
/// `inside` 는 안쪽 주소 판정 — 앱은 `is_inside`, 시험은 시험 서버만 바깥으로 치는 판정을 넘긴다
pub fn starts_inside(url: &Url, inside: fn(IpAddr) -> bool) -> bool {
    if literal_inside(url, inside) {
        return true;
    }
    let (Some(host), Some(port)) = (url.host_str(), url.port_or_known_default()) else {
        return false;
    };
    use std::net::ToSocketAddrs;
    (host, port)
        .to_socket_addrs()
        .map(|found| {
            // 바깥 주소가 하나라도 섞이면 바깥으로 친다 — 바깥 이름이 안쪽 주소를 끼워 울타리를 끄지 못하게
            let ips: Vec<IpAddr> = found.map(|a| a.ip()).collect();
            !ips.is_empty() && ips.into_iter().all(inside)
        })
        .unwrap_or(false)
}

/// 받은 바이트를 글로 — 응답 머리의 charset, 없으면 HTML `<meta charset>`·`http-equiv`, 그래도 없으면 UTF-8
pub fn decode_page(body: &[u8], charset: Option<&str>, html: bool) -> String {
    let label = charset
        .map(str::to_string)
        .or_else(|| html.then(|| meta_charset(body)).flatten());
    let encoding = label
        .and_then(|l| encoding_rs::Encoding::for_label(l.trim().as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    let (text, _, _) = encoding.decode(body);
    text.into_owned()
}

/// 문서 앞 1024바이트의 `charset=` — `<meta charset="euc-kr">`·`content="text/html; charset=euc-kr"` 둘 다
fn meta_charset(body: &[u8]) -> Option<String> {
    let head = &body[..body.len().min(1024)];
    let lower = String::from_utf8_lossy(head).to_ascii_lowercase();
    let mut from = 0;
    while let Some(off) = lower[from..].find("<meta") {
        let start = from + off;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        let tag = &lower[start..end];
        if let Some(at) = tag.find("charset=") {
            let value: String = tag[at + 8..]
                .trim_start_matches(['"', '\'', ' '])
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
                .collect();
            if !value.is_empty() {
                return Some(value);
            }
        }
        from = end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_addresses_match_the_old_table() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.31.0.1",
            "192.168.0.10",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "::ffff:127.0.0.1",
            "fd00::1",
            "fe80::1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::",
        ] {
            assert!(is_inside(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "2606:4700::1111", "1.1.1.1"] {
            assert!(!is_inside(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn a_korean_page_is_read_with_its_declared_charset() {
        let (bytes, _, _) = encoding_rs::EUC_KR.encode("<p>한글 본문</p>");
        let html = [
            b"<html><head><meta charset=\"euc-kr\"></head><body>".as_slice(),
            &bytes,
        ]
        .concat();
        assert!(decode_page(&html, None, true).contains("한글 본문"));
        let legacy = [
            b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=EUC-KR\">".as_slice(),
            &bytes,
        ]
        .concat();
        assert!(decode_page(&legacy, None, true).contains("한글 본문"));
        assert!(decode_page(&bytes, Some("euc-kr"), false).contains("한글 본문"));
        assert_eq!(decode_page("그냥 글".as_bytes(), None, true), "그냥 글");
    }

    #[test]
    fn content_type_parameters_are_split() {
        assert_eq!(
            media_type(Some("Text/HTML; charset=\"UTF-8\"")),
            ("text/html".into(), Some("UTF-8".into()))
        );
        assert_eq!(media_type(None), (String::new(), None));
    }
}
