use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::Deserialize;

const CHANNEL: &str =
    "https://api.github.com/repos/abuAbdur-rahman/win-widget/releases?per_page=30";
const INSTALLER: &str = "DeskTiles-Windows-x64-Setup.exe";
const SIGNATURE: &str = "DeskTiles-Windows-x64-Setup.exe.minisig";
const PORTABLE: &str = "DeskTiles-Windows-x64.zip";
const PUBLIC_KEY: Option<&str> = option_env!("DESKTILES_UPDATE_PUBLIC_KEY");
fn public_key() -> Option<&'static str> {
    PUBLIC_KEY.filter(|key| !key.trim().is_empty())
}

const MAX_INSTALLER: usize = 32 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Clone)]
pub struct Available {
    version: Version,
}

pub enum Event {
    Current,
    NoReleases,
    Available(Available),
    Manual {
        version: Version,
        reason: ManualReason,
    },
    Progress(Transfer),
    Verifying,
    Ready(PathBuf),
    Failed(Failure),
}

#[derive(Clone, Copy)]
pub enum ManualReason {
    PortableZip,
    NoSignedSetup,
    NoVerificationKey,
}

impl ManualReason {
    pub fn message(self) -> &'static str {
        match self {
            Self::PortableZip => {
                "This release offers a portable ZIP, not a signed setup. See the release page."
            }
            Self::NoSignedSetup => {
                "There’s no signed setup for this release. See the release page for details."
            }
            Self::NoVerificationKey => {
                "This copy can’t verify updates. Get DeskTiles Setup from the release page."
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Transfer {
    pub received: usize,
    pub total: Option<u64>,
}

impl Transfer {
    pub fn percentage(self) -> Option<u8> {
        self.total
            .filter(|total| *total > 0)
            .map(|total| ((self.received as u64).saturating_mul(100) / total).min(100) as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Connection,
    Timeout,
    GitHubBusy,
    InvalidRelease,
    Unverified,
    Save,
    Interrupted,
}

impl Failure {
    pub fn message(self) -> (&'static str, &'static str) {
        match self {
            Self::Connection => (
                "Couldn’t reach GitHub",
                "Check your internet connection, then try again.",
            ),
            Self::Timeout => (
                "The connection timed out",
                "GitHub took too long to respond. Try again when your connection is stable.",
            ),
            Self::GitHubBusy => (
                "GitHub is temporarily unavailable",
                "Wait a moment, then try again.",
            ),
            Self::InvalidRelease => (
                "This update isn’t ready to install",
                "GitHub didn’t return a usable release. Check for updates again later.",
            ),
            Self::Unverified => (
                "Couldn’t verify the update",
                "DeskTiles didn’t run the installer. Check for updates again later.",
            ),
            Self::Save => (
                "Couldn’t save the installer",
                "Make sure you have free disk space and can write to your app data folder.",
            ),
            Self::Interrupted => (
                "The update check stopped",
                "Try checking for updates again.",
            ),
        }
    }

    pub fn retry_download(self) -> bool {
        matches!(
            self,
            Self::Connection | Self::Timeout | Self::GitHubBusy | Self::Save
        )
    }

    fn request(error: &ureq::Error) -> Self {
        match error {
            ureq::Error::Timeout(_) => Self::Timeout,
            ureq::Error::Io(error) => Self::transfer(error),
            ureq::Error::StatusCode(429 | 500..=599) => Self::GitHubBusy,
            ureq::Error::StatusCode(_)
            | ureq::Error::BodyExceedsLimit(_)
            | ureq::Error::Json(_) => Self::InvalidRelease,
            _ => Self::Connection,
        }
    }

    fn transfer(error: &io::Error) -> Self {
        if let Some(error) = error
            .get_ref()
            .and_then(|cause| cause.downcast_ref::<ureq::Error>())
        {
            Self::request(error)
        } else if error.kind() == io::ErrorKind::TimedOut {
            Self::Timeout
        } else {
            Self::Connection
        }
    }
}

pub fn check() -> Receiver<Event> {
    start(|agent, events| {
        let current =
            Version::parse(env!("CARGO_PKG_VERSION")).map_err(|_| Failure::Interrupted)?;
        let mut response = agent
            .get(CHANNEL)
            .call()
            .map_err(|error| Failure::request(&error))?;
        let releases: Vec<Release> = response
            .body_mut()
            .with_config()
            .limit(1024 * 1024)
            .read_json()
            .map_err(|error| Failure::request(&error))?;
        let event = select_update(&current, releases, public_key().is_some());
        let _ = events.send(event);
        Ok(())
    })
}

fn select_update(current: &Version, releases: Vec<Release>, has_key: bool) -> Event {
    let newest = releases
        .into_iter()
        .filter(|release| !release.draft && (!release.prerelease || !current.pre.is_empty()))
        .filter_map(|release| {
            let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
            Some((version, release))
        })
        .max_by(|(left, _), (right, _)| left.cmp_precedence(right));
    let Some((version, release)) = newest else {
        return Event::NoReleases;
    };
    if !version.cmp_precedence(current).is_gt() {
        return Event::Current;
    }

    let has_asset = |name| {
        let expected = asset_url(&version, name);
        release
            .assets
            .iter()
            .any(|asset| asset.name == name && asset.browser_download_url == expected)
    };
    if !has_asset(INSTALLER) || !has_asset(SIGNATURE) {
        let reason = if has_asset(PORTABLE) {
            ManualReason::PortableZip
        } else {
            ManualReason::NoSignedSetup
        };
        Event::Manual { version, reason }
    } else if !has_key {
        Event::Manual {
            version,
            reason: ManualReason::NoVerificationKey,
        }
    } else {
        Event::Available(Available { version })
    }
}

pub fn release_url(version: &Version) -> String {
    format!("https://github.com/abuAbdur-rahman/win-widget/releases/tag/v{version}")
}

impl Available {
    pub fn version(&self) -> &Version {
        &self.version
    }
}

pub fn download(update: Available) -> Receiver<Event> {
    start(move |agent, events| {
        let key = PublicKey::from_base64(public_key().ok_or(Failure::Unverified)?.trim())
            .map_err(|_| Failure::Unverified)?;
        let installer_url = asset_url(&update.version, INSTALLER);
        let signature_url = asset_url(&update.version, SIGNATURE);
        let signature = get_bytes(agent, &signature_url, 8192, |_| {})?;
        let signature =
            Signature::decode(std::str::from_utf8(&signature).map_err(|_| Failure::Unverified)?)
                .map_err(|_| Failure::Unverified)?;
        let installer = get_bytes(agent, &installer_url, MAX_INSTALLER, |progress| {
            let _ = events.send(Event::Progress(progress));
        })?;
        let _ = events.send(Event::Verifying);
        key.verify(&installer, &signature, false)
            .map_err(|_| Failure::Unverified)?;
        if signature.trusted_comment() != format!("DeskTiles {}", update.version) {
            return Err(Failure::Unverified);
        }

        let local = std::env::var_os("LOCALAPPDATA").ok_or(Failure::Save)?;
        let folder = PathBuf::from(local)
            .join("DeskTiles")
            .join("updates")
            .join(update.version.to_string());
        std::fs::create_dir_all(&folder).map_err(|_| Failure::Save)?;
        let path = folder.join(INSTALLER);
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, installer).map_err(|_| Failure::Save)?;
        std::fs::rename(temporary, &path).map_err(|_| Failure::Save)?;
        let _ = events.send(Event::Ready(path));
        Ok(())
    })
}

fn get_bytes(
    agent: &ureq::Agent,
    url: &str,
    limit: usize,
    progress: impl FnMut(Transfer),
) -> Result<Vec<u8>, Failure> {
    let mut response = agent
        .get(url)
        .call()
        .map_err(|error| Failure::request(&error))?;
    let total = response.body().content_length();
    read_asset(response.body_mut().as_reader(), limit, total, progress)
}

fn read_asset(
    mut source: impl Read,
    limit: usize,
    total: Option<u64>,
    mut progress: impl FnMut(Transfer),
) -> Result<Vec<u8>, Failure> {
    if total.is_some_and(|bytes| bytes > limit as u64) {
        return Err(Failure::InvalidRelease);
    }
    let report = |received| Transfer { received, total };
    progress(report(0));
    let mut data = Vec::new();
    let mut buffer = [0; 16 * 1024];
    let mut last_report = Instant::now();
    loop {
        let bytes = match source.read(&mut buffer) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(Failure::transfer(&error)),
        };
        if bytes == 0 {
            break;
        }
        if bytes > limit - data.len() {
            return Err(Failure::InvalidRelease);
        }
        data.extend_from_slice(&buffer[..bytes]);
        if last_report.elapsed() >= Duration::from_millis(100) {
            progress(report(data.len()));
            last_report = Instant::now();
        }
    }
    progress(report(data.len()));
    Ok(data)
}

fn asset_url(version: &Version, file: &str) -> String {
    format!("https://github.com/abuAbdur-rahman/win-widget/releases/download/v{version}/{file}")
}

fn start(
    work: impl FnOnce(&ureq::Agent, &Sender<Event>) -> Result<(), Failure> + Send + 'static,
) -> Receiver<Event> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let config = ureq::Agent::config_builder()
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent("DeskTiles Windows updater")
            .build();
        if let Err(error) = work(&config.into(), &sender) {
            let _ = sender.send(Event::Failed(error));
        }
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, names: &[&str], draft: bool) -> Release {
        let version = Version::parse(tag).unwrap();
        Release {
            tag_name: format!("v{tag}"),
            draft,
            prerelease: !version.pre.is_empty(),
            assets: names
                .iter()
                .map(|name| Asset {
                    name: (*name).to_owned(),
                    browser_download_url: asset_url(&version, name),
                })
                .collect(),
        }
    }

    #[test]
    fn reports_latest_portable_release_instead_of_up_to_date() {
        let current = Version::parse("0.0.1-alpha.3").unwrap();
        let releases = vec![
            release("1.0.0-alpha.4", &["DeskTiles-Windows-x64.zip"], false),
            release("1.0.0-alpha.5", &[INSTALLER, SIGNATURE], true),
        ];
        assert!(matches!(
            select_update(&current, releases, false),
            Event::Manual { version, reason: ManualReason::PortableZip }
                if version == Version::parse("1.0.0-alpha.4").unwrap()
        ));
    }

    #[test]
    fn only_offers_install_when_both_assets_and_key_are_present() {
        let current = Version::parse("1.0.0-alpha.4").unwrap();
        assert!(matches!(
            select_update(
                &current,
                vec![release("1.0.0-alpha.5", &[INSTALLER, SIGNATURE], false)],
                true
            ),
            Event::Available(_)
        ));
        assert!(matches!(
            select_update(
                &current,
                vec![release("1.0.0-alpha.5", &[INSTALLER], false)],
                true
            ),
            Event::Manual { .. }
        ));
        assert!(matches!(
            select_update(
                &current,
                vec![release("1.0.0-alpha.5", &[INSTALLER, SIGNATURE], false)],
                false
            ),
            Event::Manual { .. }
        ));
    }

    #[test]
    fn distinguishes_current_from_an_empty_release_channel() {
        let alpha = Version::parse("1.0.0-alpha.4").unwrap();
        let stable = Version::parse("1.0.0").unwrap();
        assert!(matches!(
            select_update(&alpha, vec![release("1.0.0-alpha.4", &[], false)], false),
            Event::Current
        ));
        assert!(matches!(
            select_update(&stable, vec![release("1.0.0-alpha.4", &[], false)], false),
            Event::NoReleases
        ));
    }

    #[test]
    fn diagnoses_dns_and_timeouts_without_exposing_os_errors() {
        let dns = ureq::Error::Io(std::io::Error::from_raw_os_error(11001));
        let timeout = ureq::Error::Timeout(ureq::Timeout::Global);
        assert_eq!(Failure::request(&dns), Failure::Connection);
        assert_eq!(Failure::request(&timeout), Failure::Timeout);
        assert_eq!(
            Failure::request(&timeout.into_io().into()),
            Failure::Timeout
        );
        assert_eq!(Failure::Connection.message().0, "Couldn’t reach GitHub");
        assert_eq!(Failure::Timeout.message().0, "The connection timed out");
    }

    #[test]
    fn download_reports_actual_bytes_and_only_uses_percent_with_a_known_size() {
        let mut updates = Vec::new();
        let contents = read_asset(&b"setup"[..], 10, Some(5), |step| updates.push(step)).unwrap();
        assert_eq!(contents, b"setup");
        assert_eq!(updates.first().unwrap().percentage(), Some(0));
        assert_eq!(updates.last().unwrap().received, 5);
        assert_eq!(updates.last().unwrap().percentage(), Some(100));

        let mut updates = Vec::new();
        read_asset(&b"setup"[..], 10, None, |step| updates.push(step)).unwrap();
        assert_eq!(updates.last().unwrap().received, 5);
        assert_eq!(updates.last().unwrap().percentage(), None);
    }

    #[test]
    fn download_rejects_oversized_assets_even_without_a_content_length() {
        assert_eq!(
            read_asset(&b"setup"[..], 4, None, |_| {}),
            Err(Failure::InvalidRelease)
        );
    }
}
