fn main() {
    match siliconfan_backend_linux::fan::find_fans(std::path::Path::new("/sys/class/hwmon")) {
        Ok(fans) if fans.is_empty() => println!("no fans on this Mac"),
        Ok(fans) => {
            for f in fans {
                println!("writable fan: {}", f.target_path().display());
            }
        }
        Err(e) => println!("no fan device: {e}"),
    }
}
