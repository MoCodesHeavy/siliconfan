use crate::platform::ADMIN_GROUP;

/// True for root or members of [`ADMIN_GROUP`] (Fedora: `wheel`, macOS: `admin`).
pub fn may_write(uid: u32) -> bool {
    uid == 0 || in_admin_group(uid)
}

#[cfg(target_os = "linux")]
fn in_admin_group(uid: u32) -> bool {
    use nix::unistd::{getgrouplist, Group, Uid, User};
    use std::ffi::CString;
    let (Ok(Some(user)), Ok(Some(admin))) = (User::from_uid(Uid::from_raw(uid)), Group::from_name(ADMIN_GROUP)) else {
        return false;
    };
    let Ok(name) = CString::new(user.name) else { return false };
    getgrouplist(&name, user.gid).map(|gs| gs.contains(&admin.gid)).unwrap_or(false)
}

// mbr_check_membership counts nested and directory groups. Tested on the j493 (macOS 27.3).
#[cfg(target_os = "macos")]
fn in_admin_group(uid: u32) -> bool {
    use nix::unistd::Group;
    type Uuid = [u8; 16];
    extern "C" {
        fn mbr_uid_to_uuid(uid: u32, uu: *mut Uuid) -> i32;
        fn mbr_gid_to_uuid(gid: u32, uu: *mut Uuid) -> i32;
        fn mbr_check_membership(user: *const Uuid, group: *const Uuid, is_member: *mut i32) -> i32;
    }
    let Ok(Some(admin)) = Group::from_name(ADMIN_GROUP) else { return false };
    let (mut u, mut g, mut member) = ([0u8; 16], [0u8; 16], 0i32);
    // SAFETY: all pointers are to live stack values of the sizes the C API expects.
    unsafe {
        mbr_uid_to_uuid(uid, &mut u) == 0
            && mbr_gid_to_uuid(admin.gid.as_raw(), &mut g) == 0
            && mbr_check_membership(&u, &g, &mut member) == 0
            && member != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_may_write() {
        assert!(may_write(0));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn admin_membership_matches_id() {
        let uid = nix::unistd::getuid().as_raw();
        let out = std::process::Command::new("id").arg("-Gn").output().unwrap();
        let in_admin = String::from_utf8_lossy(&out.stdout).split_whitespace().any(|g| g == "admin");
        assert_eq!(may_write(uid), uid == 0 || in_admin);
        assert!(!may_write(70), "_www is a standard account");
    }

    #[test]
    fn unknown_uid_may_not_write() {
        assert!(!may_write(4_000_000_000));
    }
}
