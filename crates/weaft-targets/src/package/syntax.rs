//! Syntax checks for manifest values: SemVer and URL shapes.

/// SemVer 2.0.0: `MAJOR.MINOR.PATCH`, no leading zeros on numeric parts, optional `-pre`/`+build`.
pub(super) fn is_valid_semver(value: &str) -> bool {
    let (without_build, build) = match value.split_once('+') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    if let Some(build) = build {
        if !is_valid_dot_idents(build, false) {
            return false;
        }
    }

    let (core, pre) = match without_build.split_once('-') {
        Some((head, tail)) => (head, Some(tail)),
        None => (without_build, None),
    };
    if let Some(pre) = pre {
        if !is_valid_dot_idents(pre, true) {
            return false;
        }
    }

    let mut parts = core.split('.');
    let valid_core = parts
        .by_ref()
        .take(3)
        .filter(|part| is_valid_numeric_ident(part))
        .count()
        == 3;
    valid_core && parts.next().is_none()
}

fn is_valid_numeric_ident(part: &str) -> bool {
    !part.is_empty()
        && part.bytes().all(|b| b.is_ascii_digit())
        && (part.len() == 1 || !part.starts_with('0'))
}

fn is_valid_dot_idents(text: &str, reject_numeric_leading_zero: bool) -> bool {
    if text.is_empty() {
        return false;
    }
    text.split('.').all(|ident| {
        if ident.is_empty()
            || !ident
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
        if reject_numeric_leading_zero && ident.bytes().all(|b| b.is_ascii_digit()) {
            return ident.len() == 1 || !ident.starts_with('0');
        }
        true
    })
}

/// URI scheme (`[A-Za-z][A-Za-z0-9+.-]*:`) followed by a non-empty rest.
pub(super) fn is_valid_url(value: &str) -> bool {
    let Some((scheme, rest)) = value.split_once(':') else {
        return false;
    };
    if rest.is_empty() {
        return false;
    }
    let mut bytes = scheme.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
}

pub(super) fn is_valid_https_url(value: &str) -> bool {
    value
        .strip_prefix("https://")
        .is_some_and(valid_web_location)
}

pub(super) fn is_valid_mcp_url(value: &str) -> bool {
    value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .is_some_and(|rest| {
            let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
            !authority.contains('@') && !rest.contains('#') && valid_web_location(rest)
        })
}

fn valid_web_location(rest: &str) -> bool {
    if rest
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\')
    {
        return false;
    }
    let (authority, _) = rest.split_once(['/', '?', '#']).unwrap_or((rest, ""));
    let host_port = match authority.split_once('@') {
        Some((userinfo, host)) if valid_authority_component(userinfo, true) => host,
        Some(_) => return false,
        None => authority,
    };
    if let Some(ipv6) = host_port.strip_prefix('[') {
        return ipv6.split_once(']').is_some_and(|(address, port)| {
            address.parse::<std::net::Ipv6Addr>().is_ok()
                && (port.is_empty() || port.strip_prefix(':').is_some_and(valid_port))
        });
    }
    let (host, port) = host_port
        .split_once(':')
        .map_or((host_port, None), |(host, port)| (host, Some(port)));
    !host.is_empty() && valid_authority_component(host, false) && port.is_none_or(valid_port)
}

fn registered_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || !byte.is_ascii() || b"-._~!$&'()*+,;=".contains(&byte)
}

fn valid_authority_component(value: &str, userinfo: bool) -> bool {
    let mut bytes = value.bytes();
    let mut decoded = Vec::new();
    while let Some(byte) = bytes.next() {
        match byte {
            b'%' => {
                let Some(high) = bytes.next().and_then(|byte| char::from(byte).to_digit(16)) else {
                    return false;
                };
                let Some(low) = bytes.next().and_then(|byte| char::from(byte).to_digit(16)) else {
                    return false;
                };
                let Ok(byte) = u8::try_from(high * 16 + low) else {
                    return false;
                };
                decoded.push(byte);
            },
            b':' if userinfo => {},
            byte if registered_name_byte(byte) => decoded.push(byte),
            _ => return false,
        }
    }
    // HTTPS consumers decode registered names before interpreting the host.
    userinfo
        || (decoded.iter().copied().all(registered_name_byte)
            && std::str::from_utf8(&decoded).is_ok_and(|host| {
                if host.contains('.')
                    && host
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || byte == b'.')
                {
                    return host.parse::<std::net::Ipv4Addr>().is_ok();
                }
                !host.chars().any(|ch| ch.is_whitespace() || ch.is_control())
            }))
}

fn valid_port(port: &str) -> bool {
    port.is_empty()
        || (port.bytes().all(|byte| byte.is_ascii_digit()) && port.parse::<u16>().is_ok())
}
