//! Outbound HTTPS GET. On Windows this uses WinHTTP from the OS, so Wisp
//! carries no TLS stack of its own. Other platforms only build for tests and
//! previews and report that the network is unavailable.

use serde_json::Value;

pub const MAX_BODY: usize = 4 << 20;

pub fn get_json(url: &str) -> Result<Value, String> {
    let body = get(url, &[])?;
    serde_json::from_slice(&body).map_err(|_| "Response is not JSON".into())
}

/// Splits `https://host[:port]/path?query` into its parts.
pub fn split_url(url: &str) -> Option<(String, u16, String)> {
    let rest = url.strip_prefix("https://")?;
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (hostport, 443),
    };
    if host.is_empty() || host.contains(['@', ' ']) {
        return None;
    }
    Some((host.to_string(), port, path.to_string()))
}

#[cfg(windows)]
pub fn get(url: &str, headers: &[(&str, &str)]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Networking::WinHttp::*;
    let (host, port, path) = split_url(url).ok_or("Only https:// addresses are allowed")?;
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    struct H(*mut core::ffi::c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    unsafe {
        let agent = w(&format!("Wisp/{}", env!("CARGO_PKG_VERSION")));
        let session = H(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0));
        if session.0.is_null() {
            return Err("Network unavailable".into());
        }
        WinHttpSetTimeouts(session.0, 5000, 6000, 8000, 10000);
        let h = w(&host);
        let conn = H(WinHttpConnect(session.0, h.as_ptr(), port, 0));
        if conn.0.is_null() {
            return Err("Cannot reach server".into());
        }
        let verb = w("GET");
        let p = w(&path);
        let req = H(WinHttpOpenRequest(conn.0, verb.as_ptr(), p.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() {
            return Err("Request failed".into());
        }
        let mut extra = String::from("Accept: application/json\r\n");
        for (k, v) in headers {
            extra.push_str(&format!("{k}: {v}\r\n"));
        }
        let hx = w(&extra);
        if WinHttpSendRequest(req.0, hx.as_ptr(), u32::MAX, std::ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return Err("No response from server".into());
        }
        let mut status: u32 = 0;
        let mut len = 4u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status as *mut u32 as *mut _,
            &mut len,
            std::ptr::null_mut(),
        );
        if !(200..300).contains(&status) {
            return Err(format!("Server answered {status}"));
        }
        let mut body = Vec::new();
        let mut buf = vec![0u8; 16 * 1024];
        loop {
            let mut read = 0u32;
            if WinHttpReadData(req.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut read) == 0 {
                return Err("Download interrupted".into());
            }
            if read == 0 {
                break;
            }
            body.extend_from_slice(&buf[..read as usize]);
            if body.len() > MAX_BODY {
                return Err("Response too large".into());
            }
        }
        Ok(body)
    }
}

/// Streams a download to `dest`, reporting progress from 0 to 100.
#[cfg(windows)]
pub fn download_to(url: &str, dest: &std::path::Path, progress: &dyn Fn(u8)) -> Result<(), String> {
    use std::io::Write;
    use windows_sys::Win32::Networking::WinHttp::*;
    let (host, port, path) = split_url(url).ok_or("Only https:// addresses are allowed")?;
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    struct H(*mut core::ffi::c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let part = dest.with_extension("download");
    unsafe {
        let agent = w(&format!("Wisp/{}", env!("CARGO_PKG_VERSION")));
        let session = H(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0));
        WinHttpSetTimeouts(session.0, 8000, 10000, 15000, 30000);
        let h = w(&host);
        let conn = H(WinHttpConnect(session.0, h.as_ptr(), port, 0));
        let verb = w("GET");
        let p = w(&path);
        let req = H(WinHttpOpenRequest(conn.0, verb.as_ptr(), p.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() || WinHttpSendRequest(req.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0 {
            return Err("Download could not start".into());
        }
        let mut status: u32 = 0;
        let mut len = 4u32;
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), &mut status as *mut u32 as *mut _, &mut len, std::ptr::null_mut());
        if status != 200 {
            return Err(format!("Server answered {status}"));
        }
        let mut total: u64 = 0;
        let mut tbuf = [0u16; 32];
        let mut tlen = (tbuf.len() * 2) as u32;
        if WinHttpQueryHeaders(req.0, 5 /* CONTENT_LENGTH */, std::ptr::null(), tbuf.as_mut_ptr() as *mut _, &mut tlen, std::ptr::null_mut()) != 0 {
            total = String::from_utf16_lossy(&tbuf[..(tlen / 2) as usize]).trim().parse().unwrap_or(0);
        }
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut f = std::io::BufWriter::new(std::fs::File::create(&part).map_err(|e| e.to_string())?);
        let mut buf = vec![0u8; 64 * 1024];
        let mut done: u64 = 0;
        let mut last_pct = 255u8;
        loop {
            let mut read = 0u32;
            if WinHttpReadData(req.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut read) == 0 {
                drop(f);
                let _ = std::fs::remove_file(&part);
                return Err("Download interrupted".into());
            }
            if read == 0 {
                break;
            }
            f.write_all(&buf[..read as usize]).map_err(|e| e.to_string())?;
            done += read as u64;
            if total > 0 {
                let pct = (done * 100 / total).min(100) as u8;
                if pct != last_pct {
                    last_pct = pct;
                    progress(pct);
                }
            }
        }
        f.flush().map_err(|e| e.to_string())?;
        drop(f);
        if total > 0 && done != total {
            let _ = std::fs::remove_file(&part);
            return Err("Download incomplete".into());
        }
        std::fs::rename(&part, dest).map_err(|e| e.to_string())
    }
}

#[cfg(not(windows))]
pub fn get(url: &str, _headers: &[(&str, &str)]) -> Result<Vec<u8>, String> {
    split_url(url).ok_or("Only https:// addresses are allowed")?;
    Err("Network requests run on Windows only".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urls() {
        assert_eq!(split_url("https://lrclib.net/api/get?x=1"), Some(("lrclib.net".into(), 443, "/api/get?x=1".into())));
        assert_eq!(split_url("https://h:8443"), Some(("h".into(), 8443, "/".into())));
        assert!(split_url("http://x/").is_none());
        assert!(split_url("https://user@evil/").is_none());
    }
}
