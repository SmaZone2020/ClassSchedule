//! 喜鹊儿账号的本地保存与自动刷新。
//!
//! 账号信息落在数据目录的 `xiqueer.json`。密码用 AES-256-GCM 加密，密钥由
//! 设备标识派生，因此文件被拷到另一台机器上无法解密；文件权限同时收紧为
//! 仅当前用户可读写。

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::storage;
use crate::xiqueer;

const KEY_SALT: &str = "class-schedule-widget::xiqueer::v1";
const AUTO_REFRESH_CHOICES: [u32; 4] = [1, 3, 7, 14];

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct AccountFile {
    school_code: String,
    school_name: String,
    account: String,
    password: String,
    #[serde(default)]
    user_name: String,
    #[serde(default)]
    term_code: String,
    #[serde(default)]
    term_name: String,
    #[serde(default)]
    auto_refresh_days: u32,
    #[serde(default)]
    last_refresh: Option<String>,
}


#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInfo {
    pub school_code: String,
    pub school_name: String,
    pub account: String,
    pub user_name: String,
    pub term_code: String,
    pub term_name: String,
    pub auto_refresh_days: u32,
    pub last_refresh: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginAccountInput {
    pub school_code: String,
    pub school_name: String,
    pub account: String,
    pub password: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub term_code: String,
    #[serde(default)]
    pub term_name: String,
}

fn account_path(app: &AppHandle) -> PathBuf {
    storage::data_dir(app).join("xiqueer.json")
}

fn host_identity() -> String {
    let name = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default();
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default();
    format!("{name}|{user}")
}

fn cipher() -> &'static Aes256Gcm {
    static CIPHER: OnceLock<Aes256Gcm> = OnceLock::new();
    CIPHER.get_or_init(|| {
        use sha2::{Digest as _, Sha256};

        let mut hasher = Sha256::new();
        hasher.update(KEY_SALT.as_bytes());
        hasher.update(host_identity().as_bytes());
        let key = hasher.finalize();
        debug_assert_eq!(key.len(), 32);
        Aes256Gcm::new_from_slice(key.as_slice()).expect("aes-256 key is 32 bytes")
    })
}

fn new_nonce() -> [u8; 12] {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&nanos.to_le_bytes()[..12]);
    nonce
}

fn encrypt_password(plain: &str) -> Result<String, String> {
    let nonce_bytes = new_nonce();
    let nonce = Nonce::from_slice(&nonce_bytes);
    let sealed = cipher()
        .encrypt(nonce, plain.as_bytes())
        .map_err(|_| "密码加密失败".to_string())?;
    let mut payload = nonce_bytes.to_vec();
    payload.extend(sealed);
    Ok(base64::engine::general_purpose::STANDARD.encode(payload))
}

fn decrypt_password(stored: &str) -> Result<String, String> {
    let raw = base64::engine::general_purpose::STANDARD
        .decode(stored.trim())
        .map_err(|_| "密码数据损坏".to_string())?;
    if raw.len() <= 12 {
        return Err("密码数据损坏".into());
    }
    let (nonce_bytes, body) = raw.split_at(12);
    let nonce = Nonce::from_slice(nonce_bytes);
    let plain = cipher()
        .decrypt(nonce, body)
        .map_err(|_| "无法解密已保存的密码".to_string())?;
    String::from_utf8(plain).map_err(|_| "密码数据损坏".to_string())
}

fn load_file(app: &AppHandle) -> Option<AccountFile> {
    let text = fs::read_to_string(account_path(app)).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_file(app: &AppHandle, file: &AccountFile) -> Result<(), String> {
    storage::ensure_data_dir(app);
    let text = serde_json::to_string_pretty(file).map_err(|e| e.to_string())?;
    let path = account_path(app);
    storage::write_atomic(&path, text.as_bytes())?;
    restrict_permissions(&path);
    Ok(())
}

#[cfg(windows)]
fn restrict_permissions(path: &PathBuf) {
    use std::os::windows::process::CommandExt;
    let target = path.to_string_lossy().to_string();
    let _ = std::process::Command::new("icacls")
        .args([&target, "/inheritance:r", "/grant:r", "%USERNAME%:F"])
        .creation_flags(0x0800_0000)
        .output();
}

#[cfg(not(windows))]
fn restrict_permissions(path: &PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

fn to_info(file: &AccountFile) -> AccountInfo {
    AccountInfo {
        school_code: file.school_code.clone(),
        school_name: file.school_name.clone(),
        account: file.account.clone(),
        user_name: file.user_name.clone(),
        term_code: file.term_code.clone(),
        term_name: file.term_name.clone(),
        auto_refresh_days: if file.auto_refresh_days == 0 {
            7
        } else {
            file.auto_refresh_days
        },
        last_refresh: file.last_refresh.clone(),
    }
}

#[tauri::command]
pub fn xiqueer_get_account(app: AppHandle) -> Result<Option<AccountInfo>, String> {
    Ok(load_file(&app).as_ref().map(to_info))
}

#[tauri::command]
pub fn xiqueer_save_account(app: AppHandle, account: LoginAccountInput) -> Result<AccountInfo, String> {
    let previous = load_file(&app);
    let encrypted = if account.password.is_empty() {
        previous
            .as_ref()
            .map(|file| file.password.clone())
            .ok_or_else(|| "请填写密码".to_string())?
    } else {
        encrypt_password(&account.password)?
    };

    let file = AccountFile {
        school_code: account.school_code,
        school_name: account.school_name,
        account: account.account,
        password: encrypted,
        user_name: account.user_name,
        term_code: account.term_code,
        term_name: account.term_name,
        auto_refresh_days: previous
            .as_ref()
            .map(|item| item.auto_refresh_days)
            .filter(|days| *days > 0)
            .unwrap_or(7),
        last_refresh: previous.and_then(|item| item.last_refresh),
    };
    save_file(&app, &file)?;
    Ok(to_info(&file))
}

#[tauri::command]
pub fn xiqueer_set_auto_refresh(app: AppHandle, days: u32) -> Result<AccountInfo, String> {
    if !AUTO_REFRESH_CHOICES.contains(&days) {
        return Err("自动刷新周期只能是 1 / 3 / 7 / 14 天".into());
    }
    let mut file = load_file(&app).ok_or_else(|| "尚未保存喜鹊儿账号".to_string())?;
    file.auto_refresh_days = days;
    save_file(&app, &file)?;
    Ok(to_info(&file))
}

#[tauri::command]
pub fn xiqueer_logout(app: AppHandle) -> Result<(), String> {
    let path = account_path(&app);
    if path.exists() {
        fs::remove_file(&path).map_err(|e| format!("删除失败: {e}"))?;
    }
    xiqueer::clear_session(&app);
    Ok(())
}

fn mark_refreshed(app: &AppHandle) {
    let Some(mut file) = load_file(app) else {
        return;
    };
    file.last_refresh = Some(now_iso());
    let _ = save_file(app, &file);
}

fn now_iso() -> String {
    // Days since epoch → calendar date, mirroring `xiqueer::iso_date`.
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let days = millis.div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let secs = millis.rem_euclid(86_400_000) / 1000;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn is_due(file: &AccountFile, today: &str) -> bool {
    let Some(last) = file.last_refresh.as_deref() else {
        return true;
    };
    let last_date = last.get(..10).unwrap_or("");
    if last_date.is_empty() {
        return true;
    }
    if last_date >= today {
        return false;
    }
    let gap = days_between(last_date, today).unwrap_or(u32::MAX);
    gap >= file.auto_refresh_days.max(1)
}

fn days_between(from: &str, to: &str) -> Option<u32> {
    let from = parse_day(from)?;
    let to = parse_day(to)?;
    u32::try_from(to - from).ok()
}

fn parse_day(text: &str) -> Option<i64> {
    let mut parts = text.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * 146_097 + day_of_era - 719_468)
}

/// 按保存的账号登录，供重启后恢复学期列表使用。
pub async fn login_from_account(app: &AppHandle) -> Result<xiqueer::LoginResult, String> {
    let file = load_file(app).ok_or_else(|| "尚未保存喜鹊儿账号".to_string())?;
    let password = decrypt_password(&file.password)?;
    xiqueer::login_with(
        app,
        &file.school_code,
        &file.school_name,
        &file.account,
        &password,
    )
    .await
}

#[tauri::command]
pub async fn xiqueer_restore_session(app: AppHandle) -> Result<xiqueer::LoginResult, String> {
    login_from_account(&app).await
}

/// 按保存的账号重新登录并导入最近一个学期，成功后写入课表。
pub async fn refresh_from_account(app: AppHandle) -> Result<String, String> {
    let file = load_file(&app).ok_or_else(|| "尚未保存喜鹊儿账号".to_string())?;
    let password = decrypt_password(&file.password)?;

    let login = xiqueer::login_with(
        &app,
        &file.school_code,
        &file.school_name,
        &file.account,
        &password,
    )
    .await?;

    let term = login
        .terms
        .iter()
        .find(|item| !file.term_code.is_empty() && item.code == file.term_code)
        .or_else(|| login.terms.iter().find(|item| item.current))
        .or_else(|| login.terms.first())
        .ok_or_else(|| "该账号没有可选学期".to_string())?;

    let result = xiqueer::import_term(&app, term.code.clone(), term.name.clone(), None).await?;
    mark_refreshed(&app);
    Ok(format!(
        "自动刷新完成：{} · {} 周，{} 节课",
        term.name, result.weeks, result.sessions
    ))
}

#[tauri::command]
pub async fn xiqueer_refresh_now(app: AppHandle) -> Result<String, String> {    refresh_from_account(app).await
}

pub async fn refresh_if_due(app: AppHandle) -> Result<Option<String>, String> {    let Some(file) = load_file(&app) else {
        return Ok(None);
    };
    if !is_due(&file, &now_iso()[..10]) {
        return Ok(None);
    }
    refresh_from_account(app).await.map(Some)
}

pub fn start_scheduler(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Let the first paint settle before touching the network.
        sleep(std::time::Duration::from_secs(20)).await;
        loop {
            if let Err(err) = refresh_if_due(app.clone()).await {
                eprintln!("[xiqueer] 自动刷新失败: {err}");
            }
            sleep(std::time::Duration::from_secs(6 * 3600)).await;
        }
    });
}

async fn sleep(duration: std::time::Duration) {
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(duration)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_round_trips_through_aes_gcm() {
        let sealed = encrypt_password("pa55-word").expect("encrypt");
        assert_ne!(sealed, "pa55-word");
        assert_eq!(decrypt_password(&sealed).expect("decrypt"), "pa55-word");
    }

    #[test]
    fn tampered_payload_is_rejected_without_panic() {
        assert!(decrypt_password("not-base64!!").is_err());
        assert!(decrypt_password("AAAA").is_err());
        let mut sealed = encrypt_password("secret").expect("encrypt");
        sealed.push_str("AAAA");
        assert!(decrypt_password(&sealed).is_err());
    }

    #[test]
    fn refresh_interval_uses_saved_days() {
        let mut file = AccountFile {
            school_code: "1".into(),
            school_name: "学校".into(),
            account: "u".into(),
            password: String::new(),
            user_name: String::new(),
            term_code: String::new(),
            term_name: String::new(),
            auto_refresh_days: 3,
            last_refresh: Some("2026-12-01T08:00:00".into()),
        };
        assert!(!is_due(&file, "2026-12-03"));
        assert!(is_due(&file, "2026-12-04"));
        file.last_refresh = None;
        assert!(is_due(&file, "2026-12-01"));
    }
}

