pub mod candidates;
pub mod config;
pub mod cross_seed;
pub mod parse;
pub mod qbt;
pub mod score;

use candidates::Filters;
use config::Settings;
use qbt::AddError;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const CATEGORY: &str = "freeleech";
const TAGS: &str = "freeleech";

pub fn run_from_env(dry_run: bool) -> Result<(), String> {
    let secret_path = std::env::var("FARMER_SECRET")
        .ok()
        .or_else(|| {
            std::env::var("CREDENTIALS_DIRECTORY")
                .ok()
                .map(|dir| format!("{dir}/crossSeedSecret"))
        })
        .ok_or("FARMER_SECRET ou CREDENTIALS_DIRECTORY requis")?;
    let json = std::fs::read_to_string(&secret_path)
        .map_err(|e| format!("secret illisible ({secret_path}) : {e}"))?;
    let env: HashMap<String, String> = std::env::vars().collect();
    let settings = config::from_secret(&json, &env, dry_run)?;
    run(&settings)
}

pub fn run(settings: &Settings) -> Result<(), String> {
    let agent = qbt::agent();
    let sid = qbt::login(
        &agent,
        &settings.qbt_base,
        &settings.qbt_user,
        &settings.qbt_password,
    )?;
    if sid.is_empty() {
        return Err("qBittorrent login failed".into());
    }

    // La catégorie existe en général déjà ; une erreur ici n'est pas fatale.
    let _ = qbt::create_category(
        &agent,
        &settings.qbt_base,
        &sid,
        CATEGORY,
        &settings.save_path,
    );

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let info = qbt::torrents_info(&agent, &settings.qbt_base, &sid, CATEGORY, now)?;
    let mut have: HashSet<String> = info.iter().map(|t| t.hash.to_lowercase()).collect();
    let mut total: i64 = info.iter().map(|t| t.size).sum();

    let cleanup =
        candidates::cleanup_indexes(&info, now, settings.clean_ratio, settings.clean_days);

    // Purge couplée : un contenu freeleech peut être la cible de liens
    // cross-seed. Supprimer la source sans ses doublons laisse des symlinks
    // morts → torrents en `error` (vécu le 2026-12-12 : 4 doublons C411).
    let (links, dups) = if cleanup.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        (
            crate::classique::cross_seed::collect_links(&settings.cross_link_dirs),
            qbt::cross_seed_duplicates(&agent, &settings.qbt_base, &sid)?,
        )
    };

    for index in cleanup {
        let torrent = &info[index];
        let days = (now - torrent.added_on) as f64 / 86400.0;
        log(&format!(
            "cleanup: {} (ratio={:.2}, {:.1}d)",
            truncate(&torrent.name, 60),
            torrent.ratio,
            days
        ));

        let dup_hashes =
            cross_seed::duplicates_for(Path::new(&torrent.content_path), &links, &dups);
        if !dup_hashes.is_empty() {
            log(&format!(
                "cleanup cross-seed: {} doublon(s) pour {}",
                dup_hashes.len(),
                truncate(&torrent.name, 60)
            ));
            if !settings.dry_run {
                for hash in &dup_hashes {
                    qbt::delete_torrents(&agent, &settings.qbt_base, &sid, hash)?;
                }
            }
        }

        if !settings.dry_run {
            qbt::delete_torrents(&agent, &settings.qbt_base, &sid, &torrent.hash)?;
        }
        have.remove(&torrent.hash.to_lowercase());
        total -= torrent.size;
    }

    let free = free_space(&settings.storage_path)?;
    if (free as i64) < settings.min_free {
        log(&format!(
            "only {:.0} GiB free, skipping",
            free as f64 / 1024f64.powi(3)
        ));
        return Ok(());
    }

    let mut feeds = Vec::new();
    for base in &settings.torznab {
        let separator = if base.contains('?') { '&' } else { '?' };
        let url = format!("{base}{separator}t=search&limit=100");
        let origin = base.split('?').next().unwrap_or(base);
        match http_get(&agent, &url)
            .and_then(|bytes| parse::parse_items(&String::from_utf8_lossy(&bytes)))
        {
            Ok(items) => feeds.push(items),
            Err(e) => log(&format!("ERROR fetching {origin}: {e}")),
        }
    }

    let filters = Filters {
        max_size: settings.max_size,
        min_seeders: settings.min_seeders,
        min_leechers: settings.min_leechers,
        allowed_prefixes: settings.allowed_prefixes.clone(),
    };
    let mut ranked = candidates::select_candidates(feeds, &filters, &have);
    candidates::rank(
        &mut ranked,
        now,
        settings.fresh_weight,
        settings.fresh_halflife_h,
    );

    let mut added = 0usize;
    for item in &ranked {
        if added as i64 >= settings.max_adds || total >= settings.max_total {
            break;
        }
        let Some(link) = item.link.as_ref() else {
            continue;
        };
        let link = link.replace("://www.yggreborn.org/", "://api.yggreborn.org/");
        let blob = match http_get(&agent, &link) {
            Ok(blob) => blob,
            Err(e) => {
                log(&format!("ERROR adding {}: {e}", truncate(&item.title, 50)));
                continue;
            }
        };
        if !blob.starts_with(b"d") {
            log(&format!(
                "ERROR adding {}: not a bencoded torrent",
                truncate(&item.title, 50)
            ));
            continue;
        }
        if !settings.dry_run {
            let filename = format!("{}.torrent", item.hash);
            let params: [(&str, &str); 3] = [
                ("category", CATEGORY),
                ("tags", TAGS),
                ("savepath", &settings.save_path),
            ];
            match qbt::add_torrent_file(&agent, &settings.qbt_base, &sid, &blob, &filename, &params)
            {
                Ok(()) => {}
                Err(AddError::Duplicate) => {
                    log(&format!("already in client: {}", truncate(&item.title, 60)));
                    have.insert(item.hash.clone());
                    continue;
                }
                Err(AddError::Other(e)) => {
                    log(&format!("ERROR adding {}: {e}", truncate(&item.title, 50)));
                    continue;
                }
            }
        }
        let score = score::swarm_score(item, now, settings.fresh_weight, settings.fresh_halflife_h);
        let age = match item.published {
            None => "?".to_string(),
            Some(published) => format!("{:.0}h", (now - published) as f64 / 3600.0),
        };
        let verb = if settings.dry_run {
            "would add"
        } else {
            "added"
        };
        log(&format!(
            "{verb}: {} ({:.2} GiB, {}S/{}L, {age}, score={score:.2})",
            truncate(&item.title, 70),
            item.size as f64 / 1024f64.powi(3),
            item.seeders,
            item.leechers
        ));
        have.insert(item.hash.clone());
        total += item.size;
        added += 1;
        if !settings.dry_run && settings.add_delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(settings.add_delay_ms));
        }
    }

    log(&format!(
        "done: {added} added, {} freeleech torrents, {:.1} GiB",
        have.len(),
        total as f64 / 1024f64.powi(3)
    ));
    Ok(())
}

pub fn log(message: &str) {
    println!("[freeleech-farmer] {message}");
}

fn truncate(raw: &str, max_chars: usize) -> String {
    raw.chars().take(max_chars).collect()
}

fn http_get(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let response = agent
        .get(url)
        .header("User-Agent", "freeleech-farmer/1.0")
        .call()
        .map_err(|e| e.to_string())?;
    response
        .into_body()
        .read_to_vec()
        .map_err(|e| e.to_string())
}

fn free_space(path: &str) -> Result<u64, String> {
    use std::ffi::CString;
    let c_path = CString::new(path).map_err(|e| e.to_string())?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return Err(format!(
            "statvfs({path}) : {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(stat.f_bavail as u64 * stat.f_frsize as u64)
}
