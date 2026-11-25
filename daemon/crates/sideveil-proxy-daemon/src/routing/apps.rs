//! Android `/data/system/packages.list` parser and multi-user UID expansion
//! for per-application split-tunneling (`-m owner --uid-owner <uid>`).

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

const PACKAGES_LIST_PATH: &str = "/data/system/packages.list";
const ANDROID_USER_ROOTS: &[&str] = &["/data/user", "/data/user_de"];
/// Android `UserHandle.PER_USER_RANGE`: `uid = user_id * 100_000 + app_id`.
pub const ANDROID_PER_USER_RANGE: u32 = 100_000;

/// Parses Android's `/data/system/packages.list` text into `package_name -> app_id`.
pub fn parse_packages_list(content: &str) -> HashMap<String, u32> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let mut cols = line.split_whitespace();
        let (Some(pkg), Some(uid_str)) = (cols.next(), cols.next()) else {
            continue;
        };
        if let Ok(app_id) = uid_str.parse::<u32>() {
            map.insert(pkg.to_owned(), app_id % ANDROID_PER_USER_RANGE);
        }
    }
    map
}

/// Discovers and deduplicates numeric Android user IDs across multiple roots
/// (e.g. `/data/user` and `/data/user_de`), always ensuring primary user `0` is present.
pub fn discover_android_user_ids(user_roots: &[&Path]) -> Vec<u32> {
    let mut users = BTreeSet::new();
    users.insert(0);
    for user_root in user_roots {
        if let Ok(entries) = fs::read_dir(user_root) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str()
                    && let Ok(user_id) = name.parse::<u32>()
                {
                    users.insert(user_id);
                }
            }
        }
    }
    users.into_iter().collect()
}

/// Expands Android package names across `user_ids` into sorted, deduplicated Linux UIDs.
pub fn expand_uids_for_users(
    packages: &[String],
    app_ids: &HashMap<String, u32>,
    user_ids: &[u32],
) -> Vec<u32> {
    let mut uids = BTreeSet::new();
    for pkg in packages {
        let Some(&app_id) = app_ids.get(pkg.trim()) else {
            continue;
        };
        for &user_id in user_ids {
            if let Some(base) = user_id.checked_mul(ANDROID_PER_USER_RANGE)
                && let Some(uid) = base.checked_add(app_id)
            {
                uids.insert(uid);
            }
        }
    }
    uids.into_iter().collect()
}

/// Resolves Android package names against `/data/system/packages.list`, `/data/user/`, and `/data/user_de/`.
pub fn resolve_app_uids(packages: &[String]) -> Vec<u32> {
    if packages.is_empty() {
        return Vec::new();
    }
    let Ok(raw) = fs::read_to_string(PACKAGES_LIST_PATH) else {
        return Vec::new();
    };
    let app_ids = parse_packages_list(&raw);
    let roots: Vec<&Path> = ANDROID_USER_ROOTS.iter().map(Path::new).collect();
    let user_ids = discover_android_user_ids(&roots);
    expand_uids_for_users(packages, &app_ids, &user_ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_packages_list_and_expands_multi_user_uids() {
        let sample = "\
com.android.chrome 10234 0 /data/user/0/com.android.chrome default:targetSdkVersion=35 none 0 1
com.example.bank 10312 0 /data/user/0/com.example.bank default:targetSdkVersion=34 none 0 1
malformed_line_without_uid
";
        let map = parse_packages_list(sample);
        assert_eq!(map.get("com.android.chrome"), Some(&10234));
        assert_eq!(map.get("com.example.bank"), Some(&10312));

        let uids = expand_uids_for_users(
            &[
                "com.android.chrome".to_owned(),
                "com.example.bank".to_owned(),
                "com.missing.app".to_owned(),
            ],
            &map,
            &[0, 10, 999],
        );
        assert_eq!(
            uids,
            vec![10234, 10312, 1_010_234, 1_010_312, 99_910_234, 99_910_312]
        );
    }

    #[test]
    fn discover_android_user_ids_includes_zero_and_numeric_dirs() {
        let dir = std::env::temp_dir().join(format!("sideveil-user-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let user_dir = dir.join("user");
        let user_de_dir = dir.join("user_de");
        fs::create_dir_all(user_dir.join("0")).expect("user 0");
        fs::create_dir_all(user_dir.join("10")).expect("user 10");
        fs::create_dir_all(user_dir.join("999")).expect("dual app user 999");
        fs::create_dir_all(user_dir.join("not-a-user")).expect("ignored dir");
        fs::create_dir_all(user_de_dir.join("10")).expect("dup user 10");
        fs::create_dir_all(user_de_dir.join("11")).expect("de-only user 11");

        assert_eq!(discover_android_user_ids(&[&user_dir]), vec![0, 10, 999]);
        assert_eq!(
            discover_android_user_ids(&[&user_dir, &user_de_dir]),
            vec![0, 10, 11, 999]
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
