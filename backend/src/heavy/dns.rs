//! How a helper looks up Loft's address.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// The program for Linux asks for the IPv4 and the IPv6 addresses at once, and its C library (musl) takes neither when one
/// answer is an error, as some DNS servers give for a name that has no IPv6 address. So a lookup that fails is done again
/// for IPv4 alone.
pub struct Dns;

impl Resolve for Dns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::task::spawn_blocking(move || found(name.as_str(), any, v4)).await??;
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

type Found = io::Result<Vec<SocketAddr>>;

fn found(name: &str, any: impl Fn(&str) -> Found, v4: impl Fn(&str) -> Found) -> Found {
    any(name).or_else(|why| v4(name).map_err(|_| why))
}

fn any(name: &str) -> Found {
    Ok((name, 0).to_socket_addrs()?.collect())
}

fn v4(name: &str) -> Found {
    let name = std::ffi::CString::new(name)?;
    let mut list = std::ptr::null_mut();
    let mut all = Vec::new();
    // SAFETY: `hints` is valid zeroed, and the list is read only when getaddrinfo made one, and freed once.
    unsafe {
        let mut hints: libc::addrinfo = std::mem::zeroed();
        (hints.ai_family, hints.ai_socktype) = (libc::AF_INET, libc::SOCK_STREAM);
        if libc::getaddrinfo(name.as_ptr(), std::ptr::null(), &hints, &mut list) != 0 {
            return Err(io::Error::other("no IPv4 address"));
        }
        let mut at = list;
        while let Some(a) = at.as_ref() {
            let ip = (*a.ai_addr.cast::<libc::sockaddr_in>()).sin_addr.s_addr;
            all.push(SocketAddrV4::new(Ipv4Addr::from(ip.to_ne_bytes()), 0).into());
            at = a.ai_next;
        }
        libc::freeaddrinfo(list);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lookup_that_fails_is_done_again_for_ipv4_alone() {
        let fails = |_: &str| -> Found { Err(io::Error::other("Try again")) };
        let local: SocketAddr = "127.0.0.1:0".parse().unwrap();
        // Twice where the hosts file has it for ::1 too.
        let again = found("localhost", fails, v4).unwrap();
        assert!(!again.is_empty() && again.iter().all(|a| *a == local), "{again:?}");
        assert_eq!(found("localhost", |_| Ok(vec![]), |_| panic!("one that works isn't")).unwrap(), []);
        assert_eq!(found("no-such-name.invalid", fails, v4).unwrap_err().to_string(), "Try again", "the first says why");
    }
}
