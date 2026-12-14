//! `cargo run -p siliconfan-backend-macos --example smc_probe -- KEY...`: type, size, attribute
//! bits and raw bytes of SMC keys (macOS only; a measurement aid for the Mac session).
#[cfg(target_os = "macos")]
fn main() {
    use siliconfan_backend_macos::os::{fourcc, SmcIo};
    let mut s = siliconfan_backend_macos::os_stub::RealSmc::open().expect("open AppleSMC");
    let keys: Vec<String> = std::env::args().skip(1).collect();
    for k in &keys {
        let Some(key) = fourcc(k) else { println!("{k}: not 4 bytes"); continue };
        match s.key_info(key) {
            Err(e) => println!("{k}: {e}"),
            Ok(i) => {
                let ty = String::from_utf8_lossy(&i.ty).to_string();
                let v = s.read_bytes(key, i.size);
                let extra = match (&v, ty.as_str()) {
                    (Ok(b), "flt ") if b.len() == 4 => format!(" = {}", f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                    (Ok(b), "ui8 ") if !b.is_empty() => format!(" = {}", b[0]),
                    _ => String::new(),
                };
                println!("{k}: type {ty:?} size {} attr {:#04x} bytes {:?}{extra}", i.size, i.attr, v.map_err(|e| e.to_string()));
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}
