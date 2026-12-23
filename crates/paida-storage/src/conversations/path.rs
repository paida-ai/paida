//! Device-local path resolution, canonical project scoping, symlink refusal,
//! and Unix `0600`/`0700` protection for the SQLite file and its side files.
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

const DB_ENV: &str = "PAIDA_DIALOGUE_DB";
const DB_FILENAME: &str = "conversations.sqlite";
const PROJECT_KEY_DOMAIN: &[u8] = b"paida-conversation-project-v1\0";
const SIDE_SUFFIXES: [&str; 3] = ["-wal", "-shm", "-journal"];

pub(super) fn default_db_path() -> Result<PathBuf, String> {
    if let Some(raw) = std::env::var_os(DB_ENV) {
        let path = PathBuf::from(raw);
        validate_db_path_syntax(&path)?;
        return Ok(path);
    }
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|s| PathBuf::from(s).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|s| PathBuf::from(s).join(".config"))
        });
    let dir = base.ok_or("找不到系统配置目录")?;
    if !dir.is_absolute() {
        return Err("系统配置目录必须是绝对路径".into());
    }
    let path = dir.join("Paida").join(DB_FILENAME);
    validate_db_path_syntax(&path)?;
    Ok(path)
}

pub(super) fn canonical_project_key(root: &Path) -> Result<(PathBuf, String), String> {
    if root.as_os_str().is_empty() {
        return Err("项目路径不能为空".into());
    }
    let canonical = fs::canonicalize(root).map_err(|_| "项目目录不存在或无法解析规范路径")?;
    #[cfg(windows)]
    let canonical = strip_verbatim_disk(canonical)?;
    if canonical.parent().is_none() {
        return Err("项目路径不能为根目录".into());
    }
    let meta = fs::metadata(&canonical).map_err(|_| "无法读取项目目录信息")?;
    if !meta.is_dir() {
        return Err("项目路径必须是目录".into());
    }
    let mut payload = Vec::from(PROJECT_KEY_DOMAIN);
    let bytes = canonical_key_bytes(&canonical);
    payload.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    payload.extend_from_slice(&bytes);
    Ok((canonical, sha256_hex(&payload)))
}

#[cfg(unix)]
fn canonical_key_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn canonical_key_bytes(path: &Path) -> Vec<u8> {
    path.as_os_str().as_encoded_bytes().to_vec()
}

#[cfg(windows)]
fn strip_verbatim_disk(root: PathBuf) -> Result<PathBuf, String> {
    use std::path::Prefix;
    match root.components().next() {
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_)) => {
            let plain = PathBuf::from(
                root.to_str()
                    .and_then(|s| s.strip_prefix(r"\\?\"))
                    .ok_or("项目路径格式无效")?,
            );
            if fs::canonicalize(&plain).map_err(|_| "项目路径无效")? == root {
                return Ok(plain);
            }
            Err("项目路径解析不一致".into())
        }
        _ => Ok(root),
    }
}

pub(super) fn validate_and_prepare_db(
    path: &Path,
    root: &Path,
    canonical_root: &Path,
) -> Result<(), String> {
    validate_db_path_syntax(path)?;
    if path.starts_with(root) || path.starts_with(canonical_root) {
        return Err("对话数据库不能位于项目目录内".into());
    }
    let parent = path.parent().ok_or("对话数据库路径无效")?;
    ensure_safe_parent_dir(parent, Some((root, canonical_root)))?;
    ensure_private_db_file(path)?;
    protect_side_files(path)?;
    Ok(())
}

pub(super) fn verify_db_and_side_files(path: &Path) -> Result<(), String> {
    validate_db_path_syntax(path)?;
    let parent = path.parent().ok_or("对话数据库路径无效")?;
    check_existing_ancestors(parent, None)?;
    verify_and_protect_regular_file(path)?;
    protect_side_files(path)?;
    Ok(())
}

pub(super) fn protect_side_files(path: &Path) -> Result<(), String> {
    for suffix in SIDE_SUFFIXES {
        let side = side_path(path, suffix);
        match fs::symlink_metadata(&side) {
            Ok(_) => verify_and_protect_regular_file(&side)?,
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) => return Err("无法检查对话数据库附属文件".into()),
        }
    }
    Ok(())
}

pub(super) fn side_path(base: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = base.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

fn validate_db_path_syntax(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("对话数据库路径不能为空".into());
    }
    if !path.is_absolute() {
        return Err("对话数据库路径必须是绝对路径".into());
    }
    let encoded = path.as_os_str().as_encoded_bytes();
    if encoded.ends_with(b"/") || (cfg!(windows) && encoded.ends_with(b"\\")) {
        return Err("对话数据库路径必须是文件路径".into());
    }
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err("对话数据库路径不能包含相对导航段".into());
    }
    if path.file_name().is_none() || path.parent().is_none() {
        return Err("对话数据库路径无效".into());
    }
    Ok(())
}

fn is_allowed_os_symlink(path: &Path) -> bool {
    cfg!(target_os = "macos") && matches!(path.to_str(), Some("/var" | "/tmp" | "/etc"))
}

fn ensure_safe_parent_dir(
    parent: &Path,
    project_roots: Option<(&Path, &Path)>,
) -> Result<(), String> {
    let mut current = PathBuf::new();
    for component in parent.components() {
        current.push(component.as_os_str());
        if matches!(component, Component::Prefix(_) | Component::RootDir) {
            continue;
        }
        if let Some((raw_root, canon_root)) = project_roots
            && (current.starts_with(raw_root) || current.starts_with(canon_root))
        {
            return Err("对话数据库不能位于项目目录内".into());
        }
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                check_dir_node(&current, &meta, project_roots.map(|(_, c)| c))?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                match fs::create_dir(&current) {
                    Ok(()) => set_private_dir_mode(&current)?,
                    Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
                    Err(_) => return Err("无法创建对话数据库目录".into()),
                }
                let meta = fs::symlink_metadata(&current).map_err(|_| "无法验证对话数据库目录")?;
                check_dir_node(&current, &meta, project_roots.map(|(_, c)| c))?;
            }
            Err(_) => return Err("无法检查对话数据库目录".into()),
        }
    }
    Ok(())
}

fn check_existing_ancestors(parent: &Path, canonical_root: Option<&Path>) -> Result<(), String> {
    let mut current = PathBuf::new();
    for component in parent.components() {
        current.push(component.as_os_str());
        if matches!(component, Component::Prefix(_) | Component::RootDir) {
            continue;
        }
        let meta = fs::symlink_metadata(&current).map_err(|_| "对话数据库目录不存在")?;
        check_dir_node(&current, &meta, canonical_root)?;
    }
    Ok(())
}

fn check_dir_node(
    dir: &Path,
    meta: &fs::Metadata,
    canonical_root: Option<&Path>,
) -> Result<(), String> {
    if meta.file_type().is_symlink() {
        if !is_allowed_os_symlink(dir) {
            return Err("对话数据库路径不能包含符号链接".into());
        }
    } else if !meta.is_dir() {
        return Err("对话数据库父路径不是目录".into());
    }
    if let Some(canon_root) = canonical_root {
        let canon = fs::canonicalize(dir).map_err(|_| "无法解析对话数据库目录规范路径")?;
        #[cfg(windows)]
        let canon = strip_verbatim_disk(canon)?;
        if canon.starts_with(canon_root) {
            return Err("对话数据库不能位于项目目录内".into());
        }
    }
    Ok(())
}

fn ensure_private_db_file(path: &Path) -> Result<(), String> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    match opts.open(path) {
        Ok(file) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))
                    .map_err(|_| "无法设置对话数据库私有权限")?;
            }
            drop(file);
            verify_and_protect_regular_file(path)
        }
        Err(e) if e.kind() == ErrorKind::AlreadyExists => verify_and_protect_regular_file(path),
        Err(_) => Err("无法创建对话数据库文件".into()),
    }
}

fn verify_and_protect_regular_file(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|_| "对话数据库文件不存在或不可访问")?;
    if meta.file_type().is_symlink() {
        return Err("对话数据库文件不能是符号链接".into());
    }
    if !meta.is_file() {
        return Err("对话数据库路径必须是普通文件".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if meta.nlink() > 1 {
            return Err("对话数据库文件不能包含硬链接".into());
        }
        if meta.permissions().mode() & 0o077 != 0 {
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))
                .map_err(|_| "无法收紧对话数据库文件权限")?;
        }
        let refreshed = fs::symlink_metadata(path).map_err(|_| "无法复核对话数据库文件权限")?;
        if refreshed.file_type().is_symlink()
            || !refreshed.is_file()
            || refreshed.nlink() > 1
            || refreshed.permissions().mode() & 0o077 != 0
        {
            return Err("对话数据库文件权限不安全".into());
        }
    }
    Ok(())
}

fn sha256_hex(data: &[u8]) -> String {
    use std::fmt::Write;
    let digest = Sha256::digest(data);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn set_private_dir_mode(dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|_| "无法设置对话数据库目录权限")?;
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::sha256_hex;

    #[test]
    fn sha256_matches_fips_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
