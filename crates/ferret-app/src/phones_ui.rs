//! Phones paired with KDE Connect: open their files, and send them the selection.
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use ferret_core::i18n::tr;
use ferret_core::phones::{self, Phone};
use ferret_core::trf;
use ferret_core::worker::{self, Job};

use crate::app::App;
use crate::tab::Location;

const EVERY: Duration = Duration::from_secs(20);

/// What a phone answered: the folder to open, or what was sent.
type Answer = Result<Option<PathBuf>, String>;

pub struct Phones {
    pub list: Vec<Phone>,
    looking: Option<Job<Vec<Phone>>>,
    looked: Option<Instant>,
    /// The one that is being asked.
    pub waiting: Option<String>,
    tell: Sender<Answer>,
    told: Receiver<Answer>,
}

impl Default for Phones {
    fn default() -> Self {
        let (tell, told) = crossbeam_channel::unbounded();
        Self {
            list: Vec::new(),
            looking: None,
            looked: None,
            waiting: None,
            tell,
            told,
        }
    }
}

impl App {
    pub(crate) fn poll_phones(&mut self) {
        while let Ok(answer) = self.phones.told.try_recv() {
            self.phones.waiting = None;
            match answer {
                Ok(Some(folder)) => self.navigate(Location::Dir(folder)),
                Ok(None) => {
                    self.toasts.info(tr("Sent: the phone receives it now"));
                }
                Err(e) => {
                    self.toasts.error(e);
                }
            }
        }
        if let Some(list) = self.phones.looking.as_ref().and_then(|job| job.drain().pop()) {
            self.phones.list = list;
            self.phones.looking = None;
        }
        // The tests do not look for the phones of who runs them.
        let shown = cfg!(target_os = "linux") && self.tips_on && self.settings.phones;
        if !shown {
            self.phones.list.clear();
            return;
        }
        let due = self.phones.looked.is_none_or(|at| at.elapsed() >= EVERY);
        if due && self.phones.looking.is_none() {
            self.phones.looked = Some(Instant::now());
            self.phones.looking = Some(worker::spawn("phones", self.waker.clone(), |out, _| {
                out.send(phones::list());
            }));
        }
    }

    pub(crate) fn open_phone(&mut self, id: &str) {
        self.ask_phone(id, |id| phones::mount(&id).map(Some));
    }

    pub(crate) fn send_to_phone(&mut self, id: &str) {
        let files: Vec<PathBuf> = self.tab().selected_paths();
        if !files.is_empty() {
            self.ask_phone(id, move |id| phones::send(&id, &files).map(|()| None));
        }
    }

    fn ask_phone(&mut self, id: &str, ask: impl FnOnce(String) -> Answer + Send + 'static) {
        if self.phones.waiting.is_some() {
            self.toasts.info(tr("Still waiting for the phone"));
            return;
        }
        let (tell, waker, id) = (self.phones.tell.clone(), self.waker.clone(), id.to_owned());
        self.phones.waiting = Some(id.clone());
        let started = std::thread::Builder::new().name("ferret-phone".into()).spawn(move || {
            let _ = tell.send(ask(id));
            waker();
        });
        if let Err(e) = started {
            self.phones.waiting = None;
            self.toasts.error(trf!("The phone cannot be asked: {e}", e = e));
        }
    }
}
