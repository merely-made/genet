use std::error::Error;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireError {
    Offline,
    NoAddress(String),
    NamesSilent(String),
    Refused,
    Silent,
    Untrusted(CertificateFault),
    Insecure(String),
    Proxy(String, ProxyFault),
    ProxyScript(String),
    Broken(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertificateFault {
    Expired,
    NotYetValid,
    OtherName,
    UnknownIssuer,
    Revoked,
    Other(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyFault {
    Silent,
    WantsLogin,
    Refused,
    Unreadable,
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offline => f.write_str("offline mode is on"),
            Self::NoAddress(host) => write!(f, "no address is known for {host}"),
            Self::NamesSilent(service) => write!(f, "the name service {service} does not answer"),
            Self::Refused => f.write_str("the server refuses the connection"),
            Self::Silent => f.write_str("the server does not answer"),
            Self::Untrusted(fault) => write!(f, "the server's certificate {fault}"),
            Self::Insecure(why) => write!(f, "no secure connection could be made: {why}"),
            Self::Proxy(proxy, fault) => write!(f, "the proxy {proxy} {fault}"),
            Self::ProxyScript(why) => write!(f, "the proxy script is of no use: {why}"),
            Self::Broken(why) => write!(f, "the connection broke off: {why}"),
        }
    }
}

impl fmt::Display for CertificateFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expired => f.write_str("has expired"),
            Self::NotYetValid => f.write_str("is not valid yet"),
            Self::OtherName => f.write_str("belongs to another name"),
            Self::UnknownIssuer => f.write_str("comes from an unknown issuer"),
            Self::Revoked => f.write_str("was revoked"),
            Self::Other(why) => write!(f, "is not accepted: {why}"),
        }
    }
}

impl fmt::Display for ProxyFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Silent => "does not answer",
            Self::WantsLogin => "asks for a name and a password",
            Self::Refused => "does not connect to this server",
            Self::Unreadable => "is no address of a proxy",
        })
    }
}

impl Error for WireError {}

#[cfg(feature = "http")]
impl WireError {
    pub(crate) fn of(error: &(dyn Error + 'static)) -> Self {
        let mut next = Some(error);
        let mut why = String::new();
        while let Some(error) = next {
            if let Some(known) = error.downcast_ref::<Self>() {
                return known.clone();
            }
            if let Some(tls) = error.downcast_ref::<rustls::Error>() {
                return Self::of_tls(tls);
            }
            why = error.to_string();
            next = match error.downcast_ref::<std::io::Error>() {
                Some(io) => match (io.get_ref(), Self::of_kind(io.kind())) {
                    (Some(inner), _) => Some(inner as &(dyn Error + 'static)),
                    (None, Some(known)) => return known,
                    (None, None) => None,
                },
                None => error.source(),
            };
        }
        Self::Broken(why)
    }

    fn of_kind(kind: std::io::ErrorKind) -> Option<Self> {
        use std::io::ErrorKind;
        match kind {
            ErrorKind::ConnectionRefused => Some(Self::Refused),
            ErrorKind::TimedOut
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::NetworkDown => Some(Self::Silent),
            _ => None,
        }
    }

    fn of_tls(error: &rustls::Error) -> Self {
        use rustls::CertificateError;
        let rustls::Error::InvalidCertificate(certificate) = error else {
            return Self::Insecure(error.to_string());
        };
        Self::Untrusted(match certificate {
            CertificateError::Expired | CertificateError::ExpiredContext { .. } => {
                CertificateFault::Expired
            },
            CertificateError::NotValidYet | CertificateError::NotValidYetContext { .. } => {
                CertificateFault::NotYetValid
            },
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. } => {
                CertificateFault::OtherName
            },
            CertificateError::UnknownIssuer => CertificateFault::UnknownIssuer,
            CertificateError::Revoked => CertificateFault::Revoked,
            other => CertificateFault::Other(other.to_string()),
        })
    }
}
