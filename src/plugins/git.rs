//! Plugins from Git: each (repository, commit) is checked out once into the
//! cache and reused from then on, offline included.

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use directories::BaseDirs;
use sha2::{Digest, Sha256};

use super::exec;

pub const CACHE_DIR_ENV: &str = "AKHOOK_CACHE_DIR";
/// How long one git command may take.
const GIT_TIMEOUT: Duration = Duration::from_secs(300);

pub fn cache_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os(CACHE_DIR_ENV).filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    let dirs = BaseDirs::new().context("cannot locate user cache directory")?;
    Ok(dirs.cache_dir().join("akhook"))
}

/// The checkout of `url` at `rev`, made on first use. A checkout is used
/// only after its HEAD was verified to be `rev`; that is recorded next to
/// it (`<rev>.ok`), so later runs need neither the network nor git. One
/// process prepares a checkout at a time; the others wait on its lock and
/// then use it.
pub fn checkout(url: &str, rev: &str) -> Result<PathBuf> {
    let shown = redact(url);
    let key = Sha256::digest(url.as_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let base = cache_dir()?.join("plugins").join(key);
    let target = base.join(rev);
    let verified = base.join(format!("{rev}.ok"));
    if verified.is_file() && target.is_dir() {
        return Ok(target);
    }
    fs::create_dir_all(&base).with_context(|| format!("creating {}", base.display()))?;
    fs::write(base.join("source"), format!("{shown}\n"))?;
    let lock = File::create(base.join(format!("{rev}.lock")))?;
    lock.lock()
        .with_context(|| format!("locking the checkout of {shown}"))?;
    if verified.is_file() && target.is_dir() {
        return Ok(target);
    }
    let staging = base.join(format!("{rev}.tmp"));
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;
    let result = (|| {
        git(&staging, &["init", "-q"], url)?;
        // Servers answer a fetch of one commit by its SHA (GitHub, GitLab
        // and git's own uploadpack.allowReachableSHA1InWant); others need
        // the whole history.
        if git(
            &staging,
            &["fetch", "-q", "--depth", "1", "--no-tags", url, rev],
            url,
        )
        .is_err()
        {
            git(
                &staging,
                &[
                    "fetch",
                    "-q",
                    "--no-tags",
                    url,
                    "+refs/*:refs/remotes/source/*",
                ],
                url,
            )?;
        }
        let commit = format!("{rev}^{{commit}}");
        git(&staging, &["rev-parse", "--verify", "-q", &commit], url)
            .with_context(|| format!("{shown} has no commit {rev}"))?;
        git(
            &staging,
            &[
                "-c",
                "advice.detachedHead=false",
                "checkout",
                "-q",
                "--detach",
                rev,
            ],
            url,
        )?;
        let head = git(&staging, &["rev-parse", "HEAD"], url)?;
        if head.trim() != rev {
            bail!("checked out {} from {shown}, not {rev}", head.trim());
        }
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(error.context(format!("fetching plugin {shown} at {rev}")));
    }
    if target.exists() {
        fs::remove_dir_all(&target)?;
    }
    fs::rename(&staging, &target)?;
    fs::write(&verified, format!("{rev}\n"))?;
    Ok(target)
}

/// Runs git with the user's own configuration and credentials, never
/// prompting for them, and returns its stdout.
fn git(dir: &Path, args: &[&str], url: &str) -> Result<String> {
    let mut command = Command::new("git");
    command
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    let output = exec::run(command, None, GIT_TIMEOUT)
        .with_context(|| format!("running git {}", args[0]))?;
    if !output.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "git {} failed ({}): {}",
            args[0],
            output.status_text(),
            stderr.trim().replace(url, &redact(url))
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The URL without credentials, for messages: `https://user:token@host/x`
/// becomes `https://host/x`.
pub fn redact(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            let host = authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host);
            format!("{scheme}://{host}{path}")
        }
        None => url.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn redacts_credentials_from_urls() {
        assert_eq!(
            redact("https://x-access-token:secret@github.com/a/b"),
            "https://github.com/a/b"
        );
        assert_eq!(redact("https://github.com/a/b"), "https://github.com/a/b");
        assert_eq!(redact("git@github.com:a/b"), "git@github.com:a/b");
    }
}
