use std::borrow::Cow;
use std::process::{Child, Command};
use std::sync::mpsc::{Receiver, TryRecvError};

use semver::Version;

use crate::update::{self, Available, Event, Failure, ManualReason, Transfer};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Check,
    RetryCheck,
    Install,
    RetryDownload,
    Open,
    Busy,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Check => "Check for updates",
            Self::RetryCheck => "Try again",
            Self::Install => "Install update",
            Self::RetryDownload => "Retry download",
            Self::Open => "Open release page",
            Self::Busy => "Please wait",
        }
    }
}

#[derive(Clone, Copy)]
pub enum Tone {
    Neutral,
    Good,
    Warning,
}

pub struct View {
    pub title: Cow<'static, str>,
    pub detail: Cow<'static, str>,
    pub tone: Tone,
    pub percent: Option<u8>,
    pub action: Action,
}

impl View {
    fn plain(action: Action, title: &'static str, detail: &'static str) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
            tone: Tone::Neutral,
            percent: None,
            action,
        }
    }
}

pub enum Stage {
    Connecting,
    Downloading(Transfer),
    Verifying,
}

impl Stage {
    fn view(&self) -> View {
        match self {
            Self::Connecting => View::plain(
                Action::Busy,
                "Preparing download…",
                "Waiting for the installer from GitHub.",
            ),
            Self::Downloading(transfer) => {
                let received = size_label(transfer.received as u64);
                let percent = transfer.percentage();
                let detail = match percent.zip(transfer.total) {
                    Some((percent, total)) => {
                        format!("{percent}% · {received} of {}", size_label(total))
                    }
                    None => format!("{received} downloaded · Total size unknown"),
                };
                View {
                    title: "Downloading update…".into(),
                    detail: detail.into(),
                    tone: Tone::Neutral,
                    percent,
                    action: Action::Busy,
                }
            }
            Self::Verifying => View::plain(
                Action::Busy,
                "Verifying download…",
                "Checking the installer’s signature.",
            ),
        }
    }
}

pub enum Problem {
    Worker(Failure),
    Launch,
    Installer,
}

impl Problem {
    fn copy(&self) -> (&'static str, &'static str) {
        match self {
            Self::Worker(failure) => failure.message(),
            Self::Launch => (
                "Windows couldn’t start setup",
                "Check Windows Security for a block before trying again.",
            ),
            Self::Installer => (
                "Setup couldn’t complete",
                "Close other DeskTiles windows, then try again.",
            ),
        }
    }
}

pub enum Panel {
    Idle,
    Checking(Receiver<Event>),
    Current,
    NoReleases,
    Available(Available),
    Manual {
        version: Version,
        reason: ManualReason,
        blocked: bool,
    },
    Transfer {
        events: Receiver<Event>,
        offer: Available,
        stage: Stage,
    },
    Installing {
        child: Child,
        offer: Available,
    },
    Finished,
    Failed {
        problem: Problem,
        retry: Option<Available>,
    },
}

impl Panel {
    pub fn action(&self) -> Action {
        match self {
            Self::Checking(_) | Self::Transfer { .. } | Self::Installing { .. } => Action::Busy,
            Self::Available(_) => Action::Install,
            Self::Manual { .. } => Action::Open,
            Self::Failed { retry: Some(_), .. } => Action::RetryDownload,
            Self::Failed { retry: None, .. } => Action::RetryCheck,
            _ => Action::Check,
        }
    }

    pub fn view(&self) -> View {
        let action = self.action();
        match self {
            Self::Idle => View::plain(
                action,
                "Check for a new version",
                concat!("You’re running DeskTiles ", env!("CARGO_PKG_VERSION"), "."),
            ),
            Self::Checking(_) => View::plain(
                action,
                "Checking for updates…",
                "Looking for a new release on GitHub.",
            ),
            Self::Current => View {
                tone: Tone::Good,
                ..View::plain(
                    action,
                    "You’re up to date",
                    "No newer release is available for this copy.",
                )
            },
            Self::NoReleases => View::plain(
                action,
                "No releases yet",
                "Check again later for a new DeskTiles release.",
            ),
            Self::Available(offer) => View {
                title: format!("DeskTiles {} is available", offer.version()).into(),
                ..View::plain(
                    action,
                    "",
                    "DeskTiles will restart after setup. Your settings stay in place.",
                )
            },
            Self::Manual { blocked: true, .. } => View {
                tone: Tone::Warning,
                ..View::plain(
                    action,
                    "Couldn’t open the release page",
                    "Set a default web browser and try again.",
                )
            },
            Self::Manual {
                version, reason, ..
            } => View {
                title: format!("DeskTiles {version} is available").into(),
                ..View::plain(action, "", reason.message())
            },
            Self::Transfer { stage, .. } => stage.view(),
            Self::Installing { .. } => View::plain(
                action,
                "Signature verified · Installing…",
                "DeskTiles will reopen when setup finishes.",
            ),
            Self::Finished => View {
                tone: Tone::Good,
                ..View::plain(
                    action,
                    "Setup finished",
                    "Reopen DeskTiles if it didn’t restart automatically.",
                )
            },
            Self::Failed { problem, .. } => {
                let (title, detail) = problem.copy();
                View {
                    tone: Tone::Warning,
                    ..View::plain(action, title, detail)
                }
            }
        }
    }

    pub fn release(&self) -> Option<Version> {
        if let Self::Manual { version, .. } = self {
            Some(version.clone())
        } else {
            None
        }
    }

    pub fn activate(&mut self, browser_opened: Option<bool>) {
        match self {
            Self::Manual { blocked, .. } => *blocked = browser_opened == Some(false),
            Self::Checking(_) | Self::Transfer { .. } | Self::Installing { .. } => {}
            Self::Available(offer)
            | Self::Failed {
                retry: Some(offer), ..
            } => {
                let offer = offer.clone();
                *self = Self::Transfer {
                    events: update::download(offer.clone()),
                    offer,
                    stage: Stage::Connecting,
                };
            }
            _ => *self = Self::Checking(update::check()),
        }
    }

    pub fn poll(&mut self) -> bool {
        if let Self::Installing { child, offer } = self {
            match child.try_wait() {
                Ok(None) => return false,
                Ok(Some(status)) if status.success() => *self = Self::Finished,
                _ => {
                    *self = Self::Failed {
                        problem: Problem::Installer,
                        retry: Some(offer.clone()),
                    }
                }
            }
            return true;
        }
        let (events, offer) = match self {
            Self::Checking(events) => (events, None),
            Self::Transfer { events, offer, .. } => (events, Some(offer.clone())),
            _ => return false,
        };
        let Some(event) = latest(events) else {
            return false;
        };
        match event {
            Event::Progress(value) => {
                if let Self::Transfer { stage, .. } = self {
                    *stage = Stage::Downloading(value);
                }
            }
            Event::Verifying => {
                if let Self::Transfer { stage, .. } = self {
                    *stage = Stage::Verifying;
                }
            }
            Event::Current => *self = Self::Current,
            Event::NoReleases => *self = Self::NoReleases,
            Event::Available(offer) => *self = Self::Available(offer),
            Event::Manual { version, reason } => {
                *self = Self::Manual {
                    version,
                    reason,
                    blocked: false,
                }
            }
            Event::Failed(failure) => {
                *self = Self::Failed {
                    problem: Problem::Worker(failure),
                    retry: offer.filter(|_| failure.retry_download()),
                };
            }
            Event::Ready(path) => {
                if let Some(offer) = offer {
                    *self = match Command::new(path).arg("/S").spawn() {
                        Ok(child) => Self::Installing { child, offer },
                        Err(_) => Self::Failed {
                            problem: Problem::Launch,
                            retry: Some(offer),
                        },
                    };
                }
            }
        }
        true
    }
}

fn latest(events: &Receiver<Event>) -> Option<Event> {
    let mut progress = None;
    loop {
        match events.try_recv() {
            Ok(event @ (Event::Progress(_) | Event::Verifying)) => progress = Some(event),
            Ok(terminal) => return Some(terminal),
            Err(TryRecvError::Empty) => return progress,
            Err(TryRecvError::Disconnected) => return Some(Event::Failed(Failure::Interrupted)),
        }
    }
}

fn size_label(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1}\u{a0}MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0}\u{a0}KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes}\u{a0}B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_view_only_draws_a_meter_for_known_size() {
        let unknown = Stage::Downloading(Transfer {
            received: 1024,
            total: None,
        })
        .view();
        assert_eq!(unknown.percent, None);
        assert!(unknown.detail.contains("Total size unknown"));
        let known = Stage::Downloading(Transfer {
            received: 1024,
            total: Some(4096),
        })
        .view();
        assert_eq!(known.percent, Some(25));
        assert_eq!(known.action.label(), Action::Busy.label());
    }

    #[test]
    fn portable_release_keeps_zip_instructions_after_opening() {
        let mut panel = Panel::Manual {
            version: Version::new(2, 0, 0),
            reason: ManualReason::PortableZip,
            blocked: false,
        };
        assert!(panel.view().detail.contains("portable ZIP"));
        panel.activate(Some(false));
        assert!(panel.view().title.contains("Couldn’t open"));
        panel.activate(Some(true));
        assert!(panel.view().detail.contains("portable ZIP"));
    }

    #[test]
    fn terminal_events_do_not_wait_for_artificial_progress_delays() {
        let (send, receive) = std::sync::mpsc::channel();
        send.send(Event::Verifying).unwrap();
        send.send(Event::Failed(Failure::Unverified)).unwrap();
        assert!(matches!(
            latest(&receive),
            Some(Event::Failed(Failure::Unverified))
        ));
    }
}
