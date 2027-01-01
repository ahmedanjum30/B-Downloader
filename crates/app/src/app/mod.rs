//! The app's state and how it reacts to everything that happens: clicks,
//! downloads progressing, the browser handing over links, the tray.
//!
//! The work for each part of the app lives in its own module; `handle`
//! passes each message to the one it belongs to.

mod add;
mod downloads;
mod motion;
mod power;
mod queue;
mod refresh;
mod report;
mod settings;
mod updates;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;

use bdownloader_core::{Category, Engine, Outcome, ProbeInfo, TorrentInfo};
use bdownloader_ipc::{AddRequest, Request};
use iced::keyboard::{self, Key, key::Named};
use iced::theme::Mode;
use iced::{Subscription, Task, Theme, clipboard, system, time, window};

pub use add::{AddDialog, Probe};
pub use power::WhenDone;
pub use refresh::RefreshDialog;
pub use report::ReportDialog;
pub use settings::{MAX_AT_ONCE, SettingsTab, choices_of};
pub use updates::Update;

use crate::item::{Item, State};
use crate::store::{self, HashKind, Settings, ThemeChoice};
use crate::themes::{self, PackState};
use crate::tray::{self, Tray, TrayAction};
use crate::update::{self, Relaunch, Release};
use crate::{browser, caption, format, instance, memory, style};

/// Where people can support BDownloader.
pub const SUPPORT_URL: &str = "https://www.patreon.com/cw/ahmedanjum30";

/// Trims memory once the window and the last download have settled.
fn trim_memory_soon() -> Task<Message> {
    Task::perform(tokio::time::sleep(Duration::from_secs(3)), |_| Message::TrimMemory)
}

/// Restores and focuses the main window (the first one opened).
fn focus_window() -> Task<Message> {
    window::oldest().and_then(|id| {
        Task::batch([
            // Brings it back if it was closed to the tray.
            window::set_mode(id, window::Mode::Windowed),
            window::minimize(id, false),
            window::gain_focus(id),
        ])
    })
}

/// How often running downloads refresh on screen.
const REFRESH: Duration = Duration::from_millis(250);
/// How often seeding torrents refresh on screen.
const SEED_REFRESH: Duration = Duration::from_secs(2);

/// Something to ask about in the Add dialog, waiting for it to be free.
enum Pending {
    /// A download from the browser, or a magnet link.
    Add(AddRequest),
    /// A download the browser is holding while its link is checked
    /// ([`Message::BrowserOffer`]); the check fills the dialog in.
    Offer(u64, AddRequest),
    /// A .torrent file opened from Explorer.
    TorrentFile(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    /// The download queue: waiting, or running as part of it.
    Queue,
    /// Torrents: magnet links and .torrent files.
    Torrents,
    /// Downloads of one kind of file.
    Category(Category),
}

impl Filter {
    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All downloads",
            Filter::Queue => "Queue",
            Filter::Torrents => "Torrents",
            Filter::Category(category) => category.name(),
        }
    }

    pub fn matches(self, item: &Item) -> bool {
        match self {
            Filter::All => true,
            Filter::Queue => item.queued,
            Filter::Torrents => item.is_torrent(),
            Filter::Category(category) => Category::of(&item.display_name()) == Some(category),
        }
    }
}

#[derive(Clone)]
pub enum Modal {
    Add(Box<AddDialog>),
    Settings(Settings),
    /// The steps shown are for this browser.
    Extension(browser::Browser),
    Refresh(Box<RefreshDialog>),
    /// A download's details: its folder, link and the like.
    Details(u64),
    /// `delete_file`: also move a finished download's file to the Recycle Bin.
    Remove {
        id: u64,
        delete_file: bool,
    },
    /// Report a problem.
    Report(Box<ReportDialog>),
    /// The downloads are done; the PC sleeps or shuts down at `deadline`.
    PowerCountdown {
        action: WhenDone,
        deadline: std::time::Instant,
    },
}

#[derive(Debug, Clone)]
pub enum Message {
    Tick,
    /// A frame passed while a dialog or Settings section animates.
    Frame(std::time::Instant),
    /// The Settings section showing measured this tall.
    SettingsSection(f32),
    Finished(u64, Result<Outcome, String>),
    /// Gives unused memory back to Windows if the app is still idle.
    TrimMemory,
    Removed,

    /// What the sidebar shows: all downloads, the queue or one type.
    Filter(Filter),
    Search(String),
    Pause(u64),
    /// Pause every running download, from the toolbar.
    PauseAll,
    /// Continue every paused or failed download, from the toolbar.
    ResumeAll,
    Resume(u64),
    /// Asks before removing a download.
    Remove(u64),
    RemoveDeleteFile(bool),
    ConfirmRemove,
    OpenFile(u64),
    ShowInFolder(u64),
    ShowDetails(u64),
    /// Opens the folder a download saves to, even before its file exists.
    OpenDownloadFolder(u64),

    OpenAdd,
    Clipboard(Option<String>),
    AddUrl(String),
    AddUrlPasted(String),
    AddUrlSubmit,
    Probed(u64, Result<ProbeInfo, String>),
    /// Pick a .torrent file on the PC.
    AddTorrentFile,
    TorrentFilePicked(Option<PathBuf>),
    TorrentProbed(u64, Result<TorrentInfo, String>),
    /// Download one of the torrent's files, or not.
    AddTorrentSelect(usize, bool),
    AddTorrentSelectAll(bool),
    /// A finished torrent stops uploading.
    StopSeeding(u64),
    /// Download it without checking the site's certificate, which failed.
    DownloadAnyway(u64),
    /// The Add dialog's link: check it again without checking its certificate.
    AddSkipCertificateCheck,
    /// The browser hands over a download and holds it while its link is
    /// checked: its dialog opens at once.
    BrowserOffer(u64, AddRequest),
    /// The check of a [`Message::BrowserOffer`]: the link's details, or why
    /// the browser keeps the download.
    BrowserChecked(u64, Result<ProbeInfo, String>),
    /// Download one of a torrent's files, or not, from its details.
    ItemTorrentFile(u64, usize, bool),
    ItemTorrentAllFiles(u64, bool),
    /// Check a torrent's files in full, like a client's "force re-check".
    RecheckTorrent(u64),
    /// Its download has stopped and the session forgot its pieces: start it again.
    RecheckReady(u64, Result<(), String>),
    SeedTick,
    AddName(String),
    AddConnections(usize),
    AddVerify(bool),
    AddHashKind(HashKind),
    AddHash(String),
    ConfirmAdd,
    /// Use the Add dialog's link to continue this unfinished download of the same file.
    ContinueExisting(u64),

    OpenSettings,
    OpenExtension,
    /// Opens the page where people can support BDownloader (Patreon).
    OpenSupport,
    /// Show the Browser extension steps for this browser.
    ExtensionBrowser(browser::Browser),
    /// Opens the extension in the browser, to add it with one click.
    AddExtension(browser::Browser),
    /// Copies the text to the clipboard and shows "Copied" next to it for a moment.
    Copy(String),
    CopiedShown(String),
    /// A request from another copy of the app or from the browser extension.
    External(Request),
    SettingsConnections(usize),
    /// Turns the speed limit in the top bar on or off.
    LimitSpeed(bool),
    /// The speed limit as typed, in MB/s.
    SpeedLimit(String),
    SettingsTheme(ThemeChoice),
    /// Download a theme, or remove it.
    ThemeAdd(style::Look),
    ThemeAdded(style::Look, Result<Vec<Vec<u8>>, String>),
    ThemeRemove(style::Look),
    SettingsCloseToTray(bool),
    SettingsAutoUpdate(bool),
    SettingsSortByType(bool),
    SettingsSeed(bool),
    /// The seed ratio as typed.
    SettingsSeedRatio(String),
    SaveSettings,

    /// Show Settings at this section, opening it if needed.
    SettingsTab(SettingsTab),
    OpenReport,
    ReportEdit(iced::widget::text_editor::Action),
    ReportIncludeLog(bool),
    /// Open the filled-in report on GitHub.
    SendReport,

    /// Save the download in the Add dialog to the queue instead of starting it.
    ConfirmAddLater,
    /// Put a stopped download in the queue.
    Enqueue(u64),
    StartQueue,
    StopQueue,
    /// Checks the time, for starting and stopping the queue on schedule.
    QueueClock,
    SettingsQueueAtOnce(usize),
    SettingsQueueStartDaily(bool),
    SettingsQueueStart(String),
    SettingsQueueStopDaily(bool),
    SettingsQueueStop(String),
    /// Turn a download's own speed limit on or off.
    ItemLimit(u64, bool),
    /// A download's own speed limit, in MB/s, as typed.
    ItemLimitText(u64, String),

    WhenDone(WhenDone),
    /// Each second of the countdown before sleeping or shutting down.
    PowerTick,
    /// Don't wait for the countdown.
    PowerNow,

    /// `manual`: from the Check now button, so report "up to date" and errors.
    CheckForUpdates {
        manual: bool,
    },
    UpdateChecked(Result<Option<Release>, String>),
    /// Download the update, or install a downloaded one and restart.
    UpdateNow,
    UpdateDownloaded(Release, Result<Outcome, String>),
    DismissUpdate,
    OpenReleasePage,
    /// The folder with the diagnostic log, for bug reports.
    OpenLogs,

    OpenRefresh(u64),
    RefreshUrl(String),
    RefreshPasted(String),
    RefreshProbed(u64, Result<ProbeInfo, String>),
    /// Open the page the download came from; its next download refreshes this one.
    RefreshFromPage,
    ConfirmRefresh,

    /// The window's close button.
    CloseRequested(window::Id),
    Resized(window::Id, f32),
    /// The dialog window's contents measured this big: the window takes their size.
    DialogWindowSized(iced::Size),
    /// Shows the dialog window, measured or not by now.
    DialogWindowShow,
    /// The main window got (true) or lost the focus.
    MainFocus(window::Id, bool),
    Tray(TrayAction),
    /// Downloads are paused and saved; leave.
    Quit,

    BrowseFolder,
    FolderPicked(Option<PathBuf>),
    CloseModal,
    SystemTheme(Mode),
    Key(keyboard::Event),
}

pub struct App {
    pub engine: Engine,
    pub settings: Settings,
    pub items: Vec<Item>,
    /// What the sidebar shows.
    pub filter: Filter,
    pub search: String,
    pub modal: Option<Modal>,
    system_dark: bool,
    next_id: u64,
    tray: Option<Tray>,
    /// Exit was chosen; downloads are being paused first.
    exiting: bool,
    /// The text most recently copied with a copy button, while "Copied" shows.
    pub copied: Option<String>,
    pub update: Update,
    /// The update banner was closed; it comes back when the update moves on.
    pub update_dismissed: bool,
    /// The window is hidden in the tray.
    window_hidden: bool,
    /// The user started the current update by hand, so show its progress.
    pub update_manual: bool,
    /// Run the downloaded installer when quitting, and how to come back.
    install_on_quit: Option<Relaunch>,
    /// Downloads from the browser and torrents waiting for their confirmation dialog.
    pending: VecDeque<Pending>,
    /// Dialogs covered by a newer one, which come back as it closes (last on top).
    covered: Vec<Modal>,
    /// The speed limit field in Settings, as typed.
    pub speed_limit_text: String,
    /// The window's width, so the layout can adapt to it.
    pub width: f32,
    /// What the PC does once the downloads are done. Never saved, so it
    /// can't turn the PC off unexpectedly after a restart.
    pub when_done: WhenDone,
    /// The queue is running: its downloads start in turn.
    pub queue_running: bool,
    /// The local time (minutes since midnight) the queue's schedule last looked at.
    clock_minute: Option<u32>,
    /// The speed limit in a download's details, as typed.
    pub item_limit_text: String,
    /// The section Settings shows.
    pub settings_tab: SettingsTab,
    /// The downloadable themes, in `themes::PACKS` order.
    pub packs: [PackState; 2],
    /// The seed ratio field in Settings, as typed.
    pub seed_ratio_text: String,
    /// The files of the torrent whose details are showing.
    pub details_torrent: Option<TorrentInfo>,
    /// Checks of downloads from the browser whose dialog isn't showing yet.
    checked: std::collections::HashMap<u64, Result<ProbeInfo, String>>,
    /// Downloads from the browser held back for the Refresh link dialog or an
    /// expired download, until their check says the app gets the file.
    held_offers: std::collections::HashMap<u64, AddRequest>,
    /// Dialogs fading in and out, and Settings sections fading in.
    pub motion: motion::Motion,
    pub main_window: Option<window::Id>,
    /// A dialog for a download from the browser, shown in a window of its own
    /// while the main window is in the tray.
    pub dialog_window: Option<window::Id>,
    /// The look the windows' title bars were last painted for.
    caption_look: style::Look,
    /// The dialog window is showing (it opens hidden until it has its size).
    dialog_window_shown: bool,
    /// The main window has the focus: someone's looking at the downloads.
    main_focused: bool,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let engine = Engine::new()
            .expect("failed to set up the HTTP client")
            .with_torrents(store::torrents_dir());
        let settings = store::load_settings();
        engine.set_speed_limit(settings.speed_limit());
        engine.set_seed_ratio(settings.seed_ratio());
        let seed_ratio_text = format::number(settings.seed_ratio);
        let speed_limit_text = format::number(settings.speed_limit_mb);
        let items: Vec<Item> = store::load_downloads().into_iter().map(Item::from_saved).collect();
        let next_id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let mut app = Self {
            engine,
            settings,
            items,
            filter: Filter::All,
            search: String::new(),
            modal: None,
            system_dark: true,
            next_id,
            tray: Tray::new(),
            exiting: false,
            copied: None,
            update: Update::Idle,
            update_dismissed: false,
            window_hidden: false,
            update_manual: false,
            install_on_quit: None,
            pending: VecDeque::new(),
            covered: Vec::new(),
            speed_limit_text,
            width: crate::WINDOW_SIZE.width,
            when_done: WhenDone::Nothing,
            queue_running: false,
            clock_minute: Some(queue::local_minute()),
            item_limit_text: String::new(),
            settings_tab: SettingsTab::General,
            packs: [PackState::Missing, PackState::Missing],
            seed_ratio_text,
            details_torrent: None,
            motion: motion::Motion::default(),
            main_window: None,
            dialog_window: None,
            caption_look: style::Look::Dark,
            dialog_window_shown: false,
            main_focused: false,
            checked: std::collections::HashMap::new(),
            held_offers: std::collections::HashMap::new(),
        };
        app.engine.set_known_torrents(app.torrent_hashes());
        // The last run didn't close properly (a crash, a power cut, Windows
        // shutting down with the app open): unfinished torrents may have
        // pieces recorded that never reached the disk, so each is checked in
        // full before it continues.
        let marker = store::running_marker();
        if marker.exists() {
            let unfinished: Vec<String> = app
                .items
                .iter()
                .filter(|i| i.state != State::Completed)
                .filter_map(|i| i.torrent.as_ref().map(|t| t.info_hash.clone()))
                .collect();
            if !unfinished.is_empty() {
                log::info!(
                    "the app didn't close properly last time; checking {} unfinished torrent(s) in full",
                    unfinished.len()
                );
                app.engine.recheck_torrents_on_start(unfinished);
            }
        }
        let _ = std::fs::write(&marker, b"");
        // Downloads that were running when the app restarted for an update.
        let engine = app.engine.clone();
        for item in app.items.iter_mut().filter(|i| i.resume) {
            item.resume = false;
            item.start(&engine);
        }
        // Finished torrents that hadn't shared enough yet.
        for item in &app.items {
            item.start_seeding(&engine);
        }

        // `BDownloader.exe URL...` starts those downloads right away; magnet
        // links and .torrent files ask which files to download first.
        let (main_window, opened) = window::open(crate::main_window());
        app.main_window = Some(main_window);
        let (fonts, mut tasks) = app.load_themes();
        app.caption_look = app.look();
        let look = app.caption_look;
        // Fonts load once there's a window to draw them (iced drops them before).
        tasks.push(opened.then(move |id| {
            let fonts = fonts.clone().into_iter().map(|f| iced::font::load(f).discard());
            Task::batch(fonts.chain([caption::paint(id, look)]))
        }));
        tasks.extend(instance::from_args().into_iter().map(|r| Task::done(Message::External(r))));
        tasks.extend([
            system::theme().map(Message::SystemTheme),
            // Give the app a moment to settle before going online.
            Task::perform(tokio::time::sleep(Duration::from_secs(5)), |_| Message::CheckForUpdates { manual: false }),
            trim_memory_soon(),
        ]);
        // Started in the background (after an update): stay in the tray, unless there is none.
        if std::env::args().any(|a| a == "--background") {
            if app.tray.is_some() {
                app.window_hidden = true;
            } else {
                tasks.push(focus_window());
            }
        }
        // Development builds only: save a picture of the window, as drawn, a few
        // seconds after start (BDOWNLOADER_SHOT=<file.bmp>[,<seconds>]).
        #[cfg(debug_assertions)]
        if let Ok(shot) = std::env::var("BDOWNLOADER_SHOT") {
            tasks.push(debug_shot(shot));
        }
        // Development builds only: open a dialog at start, for screenshots.
        #[cfg(debug_assertions)]
        match std::env::var("BDOWNLOADER_OPEN").as_deref() {
            Ok("extension") => app.modal = Some(Modal::Extension(browser::Browser::Firefox)),
            Ok("settings") => app.modal = Some(Modal::Settings(app.settings.clone())),
            Ok("themes") => {
                app.modal = Some(Modal::Settings(app.settings.clone()));
                app.settings_tab = SettingsTab::Themes;
            }
            Ok("add") => app.modal = Some(Modal::Add(Box::new(AddDialog::new(&app.settings)))),
            _ => {}
        }
        (app, Task::batch(tasks))
    }

    /// Shows the window, also when it was hidden in the tray. A dialog in a
    /// window of its own moves into it.
    fn show_window(&mut self) -> Task<Message> {
        self.window_hidden = false;
        Task::batch([self.close_dialog_window(), focus_window()])
    }

    /// Shows a dialog for a download from the browser: in the main window
    /// when it's open; while it's in the tray, in a window of its own, so the
    /// whole app doesn't come up for one download.
    fn show_dialog(&mut self) -> Task<Message> {
        if !self.window_hidden || self.tray.is_none() {
            return self.show_window();
        }
        if let Some(id) = self.dialog_window {
            return window::gain_focus(id);
        }
        let (id, opened) = window::open(window::Settings {
            size: iced::Size::new(600.0, 560.0),
            position: window::Position::Centered,
            // Opens hidden, and shows once it has its contents' size.
            visible: false,
            resizable: false,
            // Opens on top of the browser it came from; once it shows, it's
            // an ordinary window again (see `reveal_dialog_window`).
            level: window::Level::AlwaysOnTop,
            icon: crate::window_icon(),
            exit_on_close_request: false,
            ..window::Settings::default()
        });
        self.dialog_window = Some(id);
        self.dialog_window_shown = false;
        let look = self.look();
        Task::batch([
            opened.then(move |id| caption::paint(id, look)),
            // In case it's never measured, it still shows.
            Task::perform(tokio::time::sleep(Duration::from_millis(400)), |_| Message::DialogWindowShow),
        ])
    }

    fn close_dialog_window(&mut self) -> Task<Message> {
        self.dialog_window_shown = false;
        self.dialog_window.take().map_or_else(Task::none, window::close)
    }

    fn reveal_dialog_window(&mut self) -> Task<Message> {
        match self.dialog_window {
            Some(id) if !self.dialog_window_shown => {
                self.dialog_window_shown = true;
                Task::batch([
                    window::set_mode(id, window::Mode::Windowed),
                    window::gain_focus(id),
                    // Shown on top, it goes back to an ordinary window, so
                    // switching to another window puts that one in front.
                    Task::perform(tokio::time::sleep(Duration::from_millis(300)), |_| ())
                        .then(move |()| window::set_level(id, window::Level::Normal)),
                ])
            }
            _ => Task::none(),
        }
    }

    fn extension_connected(&mut self) {
        if !self.settings.extension_connected {
            self.settings.extension_connected = true;
            let _ = store::save_settings(&self.settings);
        }
    }

    pub fn title(&self, window: window::Id) -> String {
        if Some(window) == self.dialog_window {
            return match &self.modal {
                Some(Modal::Refresh(_)) => "Refresh download link — B-Downloader".into(),
                _ => "Add download — B-Downloader".into(),
            };
        }
        let active: Vec<&Item> = self.items.iter().filter(|i| i.state.is_running()).collect();
        match active.as_slice() {
            [] => "B-Downloader".into(),
            [one] => format!("{:.0}% · {} — B-Downloader", one.fraction() * 100.0, one.display_name()),
            many => format!("{} downloads — B-Downloader", many.len()),
        }
    }

    pub fn theme(&self, _window: window::Id) -> Theme {
        self.current_theme()
    }

    pub fn current_theme(&self) -> Theme {
        self.look().theme()
    }

    /// The look to draw with. While Settings is open, the theme picked there
    /// shows at once; Save keeps it, closing without saving goes back.
    pub fn look(&self) -> style::Look {
        let theme = match &self.modal {
            Some(Modal::Settings(draft)) => draft.theme,
            _ => self.settings.theme,
        };
        let system = if self.system_dark { style::Look::Dark } else { style::Look::Light };
        match theme {
            ThemeChoice::System => system,
            ThemeChoice::Dark => style::Look::Dark,
            ThemeChoice::Light => style::Look::Light,
            // A downloaded theme shows once its fonts are here; until then, the system's.
            ThemeChoice::Graphite | ThemeChoice::GraphiteDark | ThemeChoice::Chalk => {
                let look = match theme {
                    ThemeChoice::Graphite => style::Look::Graphite,
                    ThemeChoice::GraphiteDark => style::Look::GraphiteDark,
                    _ => style::Look::Chalk,
                };
                if self.pack_state(look) == Some(&PackState::Ready) {
                    look
                } else {
                    system
                }
            }
        }
    }

    /// Where a downloadable theme stands (for Graphite Dark, Graphite's, whose
    /// fonts it uses).
    pub fn pack_state(&self, look: style::Look) -> Option<&PackState> {
        themes::PACKS.iter().position(|p| p.look == look.pack_look()).map(|i| &self.packs[i])
    }

    /// The fonts of the themes added before, to load. A theme that's chosen
    /// but missing (chosen when the app still came with it, or its files were
    /// deleted) downloads again: the tasks.
    fn load_themes(&mut self) -> (Vec<Vec<u8>>, Vec<Task<Message>>) {
        let (mut fonts, mut tasks) = (Vec::new(), Vec::new());
        for (i, pack) in themes::PACKS.iter().enumerate() {
            if let Some(found) = themes::read(pack) {
                self.packs[i] = PackState::Ready;
                fonts.extend(found);
            } else if settings::choices_of(pack.look).iter().any(|&(c, _)| c == self.settings.theme) {
                tasks.push(self.add_theme(pack.look));
            }
        }
        (fonts, tasks)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subscriptions = vec![
            keyboard::listen().map(Message::Key),
            system::theme_changes().map(Message::SystemTheme),
            Subscription::run(instance::listen),
            Subscription::run(tray::events),
            window::close_requests().map(Message::CloseRequested),
            window::resize_events().map(|(id, size)| Message::Resized(id, size.width)),
            window::events().filter_map(|(id, event)| match event {
                window::Event::Focused => Some(Message::MainFocus(id, true)),
                window::Event::Unfocused => Some(Message::MainFocus(id, false)),
                _ => None,
            }),
        ];
        #[cfg(target_os = "macos")]
        subscriptions.extend([Subscription::run(crate::open_events::events), Subscription::run(instance::listen_safari)]);
        if self.items.iter().any(|i| i.handle.is_some()) || matches!(self.update, Update::Downloading { .. }) {
            subscriptions.push(time::every(REFRESH).map(|_| Message::Tick));
        }
        if self.settings.seed && self.items.iter().any(Item::may_seed) {
            subscriptions.push(time::every(SEED_REFRESH).map(|_| Message::SeedTick));
        }
        if self.settings.queue_start_daily || self.settings.queue_stop_daily {
            subscriptions.push(time::every(Duration::from_secs(20)).map(|_| Message::QueueClock));
        }
        if self.motion.is_animating(std::time::Instant::now()) {
            subscriptions.push(window::frames().map(Message::Frame));
        }
        if matches!(self.modal, Some(Modal::PowerCountdown { .. })) {
            subscriptions.push(time::every(Duration::from_secs(1)).map(|_| Message::PowerTick));
        }
        Subscription::batch(subscriptions)
    }

    pub fn count(&self, filter: Filter) -> usize {
        self.items.iter().filter(|i| filter.matches(i)).count()
    }

    /// Shows these downloads (from the sidebar).
    fn show(&mut self, filter: Filter) {
        self.filter = filter;
    }

    /// Items shown for the current filter and search, newest first.
    pub fn visible(&self) -> impl Iterator<Item = &Item> {
        let search = self.search.trim().to_lowercase();
        self.items
            .iter()
            .rev()
            .filter(move |i| self.filter.matches(i) && (search.is_empty() || i.display_name().to_lowercase().contains(&search)))
    }

    fn item(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// The torrents in the list.
    fn torrent_hashes(&self) -> Vec<String> {
        self.items
            .iter()
            .filter_map(|i| i.torrent.as_ref().map(|t| t.info_hash.clone()))
            .collect()
    }

    fn save(&self) {
        self.engine.set_known_torrents(self.torrent_hashes());
        let saved: Vec<_> = self.items.iter().map(Item::to_saved).collect();
        // Losing the list is annoying but not fatal; the downloads themselves keep their own resume files.
        let _ = store::save_downloads(&saved);
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.update_app(message);
        // A new theme, or one previewed in Settings: the title bars follow.
        let look = self.look();
        if look == self.caption_look {
            return task;
        }
        self.caption_look = look;
        let repaint = [self.main_window, self.dialog_window]
            .into_iter()
            .flatten()
            .map(|id| caption::paint(id, look));
        Task::batch(std::iter::once(task).chain(repaint))
    }

    fn update_app(&mut self, message: Message) -> Task<Message> {
        // The routine refreshes never close a dialog, so they skip keeping a
        // copy of it for its fade-out.
        let routine = matches!(
            message,
            Message::Tick | Message::SeedTick | Message::QueueClock | Message::Frame(_) | Message::SettingsSection(_)
        );
        let before = self.modal.as_ref().map(std::mem::discriminant);
        let snapshot = if routine { None } else { self.modal.clone() };
        let tab = self.settings_tab;
        let added = self.items.len();
        let task = self.update_dialogs(message);
        let after = self.modal.as_ref().map(std::mem::discriminant);
        self.motion.follow(before, snapshot, after, tab != self.settings_tab);
        // While the window is in the tray, a download added says so.
        if self.window_hidden && self.items.len() > added {
            self.notify_added(added);
        }
        // Its dialog is done: the dialog's own window goes (it doesn't fade out).
        if self.dialog_window.is_some() && self.modal.is_none() {
            self.motion.closing = None;
            return Task::batch([task, self.close_dialog_window()]);
        }
        task
    }

    /// A notification for the downloads added from index `from` on.
    fn notify_added(&self, from: usize) {
        let added = &self.items[from..];
        let queued = added.iter().all(|i| i.queued);
        let title = match (added.len(), queued) {
            (1, false) => "Download added".to_owned(),
            (1, true) => "Added to the queue".to_owned(),
            (n, false) => format!("{n} downloads added"),
            (n, true) => format!("{n} downloads added to the queue"),
        };
        let names: Vec<String> = added.iter().map(Item::display_name).collect();
        crate::notify::show(&title, &names.join(", "));
    }

    fn update_dialogs(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        // Once no dialog is showing, the next download from the browser asks for confirmation.
        if self.modal.is_none()
            && !self.exiting
            && let Some(pending) = self.pending.pop_front()
        {
            let request = match pending {
                Pending::Add(request) => request,
                Pending::Offer(id, request) => {
                    let mut dialog = AddDialog::from_request(&self.settings, request);
                    dialog.offer = Some(id);
                    dialog.probe = Probe::Checking;
                    self.modal = Some(Modal::Add(Box::new(dialog)));
                    return Task::batch([task, self.apply_check(id)]);
                }
                Pending::TorrentFile(path) => {
                    self.modal = Some(Modal::Add(Box::new(AddDialog::from_torrent_file(&self.settings, &path))));
                    return Task::batch([task, self.probe()]);
                }
            };
            // "Open download page" was used for an expired download: this is likely its new link.
            if let Some(id) = self.items.iter().find(|i| i.awaiting_link).map(|i| i.id) {
                if let Some(item) = self.item(id) {
                    item.awaiting_link = false;
                }
                return Task::batch([task, self.open_refresh(id, Some(request))]);
            }
            self.modal = Some(Modal::Add(Box::new(AddDialog::from_request(&self.settings, request))));
            return Task::batch([task, self.probe()]);
        }
        // The dialog underneath comes back. A link check that finished while
        // it was covered went unseen, so it runs again.
        if self.modal.is_none()
            && !self.exiting
            && let Some(covered) = self.covered.pop()
        {
            // A browser download's dialog takes its check's answer, which may have come meanwhile.
            if let Modal::Add(dialog) = &covered
                && let Some(id) = dialog.offer.filter(|_| matches!(dialog.probe, Probe::Checking))
            {
                self.modal = Some(covered);
                return Task::batch([task, self.apply_check(id)]);
            }
            let recheck = match &covered {
                Modal::Add(dialog) => matches!(dialog.probe, Probe::Checking).then_some(false),
                Modal::Refresh(dialog) => matches!(dialog.probe, Probe::Checking).then_some(true),
                _ => None,
            };
            self.modal = Some(covered);
            return match recheck {
                Some(false) => Task::batch([task, self.probe()]),
                Some(true) => Task::batch([task, self.refresh_probe()]),
                None => task,
            };
        }
        // A ready update waits for idle moments, such as a dialog closing.
        if matches!(self.update, Update::Ready { .. }) && !self.exiting {
            return Task::batch([task, self.install_if_idle()]);
        }
        task
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            m @ (Message::Pause(_)
            | Message::Resume(_)
            | Message::Remove(_)
            | Message::RemoveDeleteFile(_)
            | Message::ConfirmRemove
            | Message::OpenFile(_)
            | Message::ShowInFolder(_)
            | Message::ShowDetails(_)
            | Message::PauseAll
            | Message::ResumeAll
            | Message::ItemTorrentFile(..)
            | Message::DownloadAnyway(_)
            | Message::ItemTorrentAllFiles(..)
            | Message::RecheckTorrent(_)
            | Message::RecheckReady(..)
            | Message::OpenDownloadFolder(_)) => return self.handle_downloads(m),
            m @ (Message::OpenAdd
            | Message::Clipboard(_)
            | Message::AddUrl(_)
            | Message::AddUrlPasted(_)
            | Message::AddUrlSubmit
            | Message::Probed(..)
            | Message::AddTorrentFile
            | Message::AddSkipCertificateCheck
            | Message::TorrentFilePicked(_)
            | Message::TorrentProbed(..)
            | Message::AddTorrentSelect(..)
            | Message::AddTorrentSelectAll(_)
            | Message::AddName(_)
            | Message::AddConnections(_)
            | Message::AddVerify(_)
            | Message::AddHashKind(_)
            | Message::AddHash(_)
            | Message::ConfirmAdd
            | Message::ConfirmAddLater
            | Message::ContinueExisting(_)) => return self.handle_add(m),
            m @ (Message::Enqueue(_)
            | Message::StartQueue
            | Message::StopQueue
            | Message::QueueClock
            | Message::ItemLimit(..)
            | Message::ItemLimitText(..)) => return self.handle_queue(m),
            m @ (Message::OpenReport | Message::ReportEdit(_) | Message::ReportIncludeLog(_) | Message::SendReport) => {
                return self.handle_report(m);
            }
            m @ (Message::OpenSettings
            | Message::SettingsTab(_)
            | Message::SettingsConnections(_)
            | Message::LimitSpeed(_)
            | Message::SpeedLimit(_)
            | Message::SettingsTheme(_)
            | Message::ThemeAdd(_)
            | Message::ThemeAdded(..)
            | Message::ThemeRemove(_)
            | Message::SettingsCloseToTray(_)
            | Message::SettingsAutoUpdate(_)
            | Message::SettingsSortByType(_)
            | Message::SettingsSeed(_)
            | Message::SettingsSeedRatio(_)
            | Message::SettingsQueueAtOnce(_)
            | Message::SettingsQueueStartDaily(_)
            | Message::SettingsQueueStart(_)
            | Message::SettingsQueueStopDaily(_)
            | Message::SettingsQueueStop(_)
            | Message::SaveSettings) => return self.handle_settings(m),
            m @ (Message::WhenDone(_) | Message::PowerTick | Message::PowerNow) => return self.handle_power(m),
            m @ (Message::CheckForUpdates { .. }
            | Message::UpdateChecked(_)
            | Message::UpdateNow
            | Message::UpdateDownloaded(..)
            | Message::DismissUpdate
            | Message::OpenReleasePage) => return self.handle_updates(m),
            m @ (Message::OpenRefresh(_)
            | Message::RefreshUrl(_)
            | Message::RefreshPasted(_)
            | Message::RefreshProbed(..)
            | Message::RefreshFromPage
            | Message::ConfirmRefresh) => return self.handle_refresh(m),

            Message::Tick => return self.tick(),
            Message::Frame(now) => self.motion.frame(now),
            Message::SettingsSection(height) => self.motion.section_measured(height),
            Message::BrowserOffer(id, add) => {
                if !add.is_valid() {
                    return Task::none();
                }
                // The Refresh link dialog, or an expired download whose page was
                // opened, is waiting for a link: it takes this one once checked.
                let refresh_waiting = matches!(&self.modal, Some(Modal::Refresh(dialog)) if !matches!(dialog.probe, Probe::Ready(_)));
                if refresh_waiting || self.items.iter().any(|i| i.awaiting_link) {
                    self.held_offers.insert(id, add);
                    return Task::none();
                }
                log::info!(
                    "download from the browser, checking it (browser's folder: {:?}, cookies: {})",
                    add.dir,
                    add.cookie_names()
                );
                // The newest download's dialog goes on top of what's open.
                // A new download means the PC stays on: the countdown goes.
                if let Some(open) = self.modal.take()
                    && !matches!(open, Modal::PowerCountdown { .. })
                {
                    self.covered.push(open);
                }
                self.pending.push_back(Pending::Offer(id, add));
                return self.show_dialog();
            }
            Message::BrowserChecked(id, result) => {
                if let Some(add) = self.held_offers.remove(&id) {
                    // Only a link the app gets is a new link for that download.
                    return match result {
                        Ok(_) => self.handle(Message::External(Request::Add(add))),
                        Err(_) => Task::none(),
                    };
                }
                self.checked.insert(id, result);
                if matches!(&self.modal, Some(Modal::Add(dialog)) if dialog.offer == Some(id)) {
                    return self.apply_check(id);
                }
            }
            Message::SeedTick => {
                let engine = self.engine.clone();
                let mut stopped = false;
                for item in &mut self.items {
                    stopped |= item.refresh_seeding(&engine);
                }
                if stopped {
                    self.save();
                }
            }
            Message::StopSeeding(id) => {
                let engine = self.engine.clone();
                if let Some(item) = self.item(id)
                    && let Some(torrent) = &mut item.torrent
                {
                    engine.stop_seeding(&torrent.info_hash);
                    torrent.seeded = true;
                    item.seeding = None;
                }
                self.save();
            }
            Message::Finished(id, result) => {
                let engine = self.engine.clone();
                let seed = self.settings.seed_ratio().is_some();
                let paused = matches!(result, Ok(Outcome::Paused));
                let notify_done = self.window_hidden || !self.main_focused;
                if let Some(item) = self.item(id) {
                    item.segments.clear();
                    item.active_connections = 0;
                    item.receiving = 0;
                    match result {
                        Ok(Outcome::Completed(path)) => {
                            item.file_name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                            item.size = Some(item.size.unwrap_or(item.downloaded));
                            item.downloaded = item.size.unwrap_or(item.downloaded);
                            item.state = State::Completed;
                            if notify_done {
                                crate::notify::show("Download complete", &item.display_name());
                            }
                            // With seeding off, a torrent is done once downloaded.
                            if !seed && let Some(torrent) = &mut item.torrent {
                                torrent.seeded = true;
                            }
                        }
                        Ok(Outcome::Paused) => item.state = State::Paused,
                        Err(e) => item.state = State::Failed(e),
                    }
                    // Done with the queue once finished or failed; a paused
                    // one (the queue was stopped) waits for its next turn.
                    if item.state != State::Paused {
                        item.queued = false;
                    }
                    // A refreshed link was confirmed while the old one was still stopping.
                    if item.resume && item.state != State::Completed {
                        item.resume = false;
                        item.start(&engine);
                    }
                }
                // The queue's next download starts before anything checks
                // whether the downloads are done.
                self.run_queue();
                self.save();
                // The tick that keeps the tray up to date stops with the last download.
                self.update_tray();
                if let Some(countdown) = self.downloads_done(paused) {
                    return Task::batch([countdown, trim_memory_soon()]);
                }
                return Task::batch([self.install_if_idle(), trim_memory_soon()]);
            }
            Message::TrimMemory => {
                if !self.items.iter().any(|i| i.handle.is_some()) && !matches!(self.update, Update::Downloading { .. }) {
                    memory::trim();
                }
            }
            Message::Removed => {}

            Message::Filter(filter) => self.show(filter),
            Message::Search(search) => self.search = search,
            Message::OpenExtension => self.modal = Some(Modal::Extension(browser::Browser::Chrome)),
            Message::OpenSupport => store::open_file(std::path::Path::new(SUPPORT_URL)),
            Message::ExtensionBrowser(chosen) => {
                if let Some(Modal::Extension(browser)) = &mut self.modal {
                    *browser = chosen;
                }
            }
            Message::AddExtension(browser) => {
                if let Err(e) = browser::add_extension(browser) {
                    log::warn!("opening the extension in {}: {e}", browser.name());
                }
            }
            Message::Copy(text) => {
                self.copied = Some(text.clone());
                let reset = text.clone();
                return Task::batch([
                    clipboard::write(text),
                    Task::perform(tokio::time::sleep(Duration::from_secs(2)), move |_| Message::CopiedShown(reset.clone())),
                ]);
            }
            Message::CopiedShown(text) => {
                // A later copy keeps its own "Copied".
                if self.copied.as_ref() == Some(&text) {
                    self.copied = None;
                }
            }
            Message::External(request) => match request {
                Request::Show => return self.show_window(),
                Request::Hello { .. } => self.extension_connected(),
                Request::OpenTorrentFile { path } => {
                    if let Some(open) = self.modal.take()
                        && !matches!(open, Modal::PowerCountdown { .. })
                    {
                        self.covered.push(open);
                    }
                    self.pending.push_back(Pending::TorrentFile(PathBuf::from(path)));
                    return self.show_dialog();
                }
                // A magnet link asks which files to download first.
                Request::Add(add) if add.start && !add.is_magnet() => {
                    self.add(add);
                    self.show(Filter::All);
                    // In the tray, the notification says it was added.
                    return if self.window_hidden && self.tray.is_some() {
                        Task::none()
                    } else {
                        self.show_window()
                    };
                }
                // From the browser: ask where to save it first. Several queue up.
                // The Refresh link dialog is waiting for a link: this is it.
                Request::Add(add)
                    if add.is_valid() && matches!(&self.modal, Some(Modal::Refresh(dialog)) if !matches!(dialog.probe, Probe::Ready(_))) =>
                {
                    if let Some(Modal::Refresh(dialog)) = &mut self.modal {
                        dialog.url = add.url.trim().to_owned();
                        dialog.headers = add.headers();
                    }
                    return Task::batch([self.show_dialog(), self.refresh_probe()]);
                }
                Request::Add(add) => {
                    if add.is_valid() {
                        log::info!(
                            "download from the browser, waiting for confirmation (browser's folder: {:?}, cookies: {})",
                            add.dir,
                            add.cookie_names()
                        );
                        // The newest download's dialog goes on top of what's open.
                        // A new download means the PC stays on: the countdown goes.
                        if let Some(open) = self.modal.take()
                            && !matches!(open, Modal::PowerCountdown { .. })
                        {
                            self.covered.push(open);
                        }
                        self.pending.push_back(Pending::Add(add));
                    }
                    return self.show_dialog();
                }
            },
            Message::OpenLogs => {
                let dir = store::data_dir().join("logs");
                let _ = std::fs::create_dir_all(&dir);
                store::open_file(&store::shown_path(&dir));
            }

            Message::Resized(id, width) => {
                if Some(id) == self.main_window {
                    self.width = width;
                }
            }
            Message::DialogWindowSized(size) => {
                if let Some(id) = self.dialog_window {
                    // Not taller than most screens: past that, it scrolls.
                    let size = iced::Size::new(size.width.ceil(), size.height.ceil().min(760.0));
                    return Task::batch([window::resize(id, size), self.reveal_dialog_window()]);
                }
            }
            Message::DialogWindowShow => return self.reveal_dialog_window(),
            Message::MainFocus(id, focused) => {
                if Some(id) == self.main_window {
                    self.main_focused = focused;
                }
            }
            // Closing the dialog's own window cancels the dialog.
            Message::CloseRequested(id) if Some(id) == self.dialog_window => self.modal = None,
            Message::CloseRequested(id) => {
                // Without a tray icon there'd be no way back to a hidden window.
                if self.settings.close_to_tray && self.tray.is_some() {
                    self.modal = None;
                    self.window_hidden = true;
                    return Task::batch([window::set_mode(id, window::Mode::Hidden), self.install_if_idle(), trim_memory_soon()]);
                }
                return self.exit();
            }
            Message::Tray(TrayAction::Open) => return self.show_window(),
            Message::Tray(TrayAction::Exit) => return self.exit(),
            Message::Quit => {
                self.save();
                // Closed properly: no torrent needs checking at the next start.
                let _ = std::fs::remove_file(store::running_marker());
                // A downloaded update installs on the way out; it was going to install anyway.
                let relaunch = self.install_on_quit.or(self.settings.auto_update.then_some(Relaunch::No));
                if let (Some(relaunch), Update::Ready { installer, .. }) = (relaunch, &self.update) {
                    let _ = update::install(installer, relaunch);
                }
                return iced::exit();
            }

            Message::BrowseFolder => {
                let start = match &self.modal {
                    Some(Modal::Add(dialog)) => dialog.dir.clone(),
                    Some(Modal::Settings(draft)) => draft.download_dir.clone(),
                    _ => return Task::none(),
                };
                return Task::perform(
                    async move {
                        rfd::AsyncFileDialog::new()
                            .set_directory(start)
                            .pick_folder()
                            .await
                            .map(|f| f.path().to_owned())
                    },
                    Message::FolderPicked,
                );
            }
            Message::FolderPicked(Some(dir)) => match &mut self.modal {
                Some(Modal::Add(dialog)) => {
                    // A folder picked for this download is used as it is.
                    dialog.dir = dir;
                    dialog.sort_by_type = false;
                }
                Some(Modal::Settings(draft)) => draft.download_dir = dir,
                _ => {}
            },
            Message::FolderPicked(None) => {}
            Message::CloseModal => self.modal = None,
            Message::SystemTheme(mode) => self.system_dark = mode != Mode::Light,
            Message::Key(keyboard::Event::KeyPressed { key, modifiers, .. }) => match key.as_ref() {
                Key::Named(Named::Escape) => self.modal = None,
                Key::Character("n" | "v") if modifiers.command() && self.modal.is_none() => return self.update(Message::OpenAdd),
                _ => {}
            },
            Message::Key(_) => {}
        }
        Task::none()
    }

    /// Pauses running downloads, so their last data is written and their
    /// progress saved, then quits. Gives up waiting after a few seconds.
    fn exit(&mut self) -> Task<Message> {
        if self.exiting {
            return Task::none();
        }
        self.exiting = true;
        let handles: Vec<_> = self.items.iter_mut().filter_map(|item| item.handle.take()).collect();
        handles.iter().for_each(|handle| handle.pause());
        Task::perform(
            async move {
                let all_paused = iced::futures::future::join_all(handles.into_iter().map(|h| h.wait()));
                let _ = tokio::time::timeout(Duration::from_secs(5), all_paused).await;
            },
            |_| Message::Quit,
        )
    }

    fn tick(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        let mut names_changed = false;
        for item in &mut self.items {
            let name_before = item.file_name.clone();
            item.refresh();
            names_changed |= item.file_name != name_before;
            if item.handle.as_ref().is_some_and(|h| h.is_finished()) {
                let handle = item.handle.take().expect("checked above");
                let id = item.id;
                tasks.push(Task::perform(
                    async move { handle.wait().await.map_err(|e| e.to_string()) },
                    move |result| Message::Finished(id, result),
                ));
            }
        }
        // The name is needed to resume after a restart.
        if names_changed {
            self.save();
        }
        if let Update::Downloading { handle, .. } = &self.update
            && handle.is_finished()
            && let Update::Downloading { release, handle } = std::mem::replace(&mut self.update, Update::Checking)
        {
            tasks.push(Task::perform(
                async move { handle.wait().await.map_err(|e| e.to_string()) },
                move |result| Message::UpdateDownloaded(release.clone(), result),
            ));
        }
        self.update_tray();
        Task::batch(tasks)
    }

    /// Shows what's downloading in the tray icon's tooltip.
    fn update_tray(&self) {
        let Some(tray) = &self.tray else { return };
        let running: Vec<&Item> = self.items.iter().filter(|i| i.state.is_running()).collect();
        let speed: f64 = running.iter().map(|i| i.rate()).sum();
        tray.set_tooltip(&match running.len() {
            0 => "B-Downloader".to_owned(),
            n => format!("B-Downloader\n{n} downloading · {}", format::speed(speed)),
        });
    }
}

/// Saves the window as the renderer drew it, `seconds` after start, as a BMP:
/// for checking the look of a development build, GPU or not.
#[cfg(debug_assertions)]
fn debug_shot(spec: String) -> Task<Message> {
    let (path, seconds) = match spec.rsplit_once(',') {
        Some((path, s)) => (path.to_owned(), s.parse().unwrap_or(8)),
        None => (spec, 8),
    };
    Task::perform(tokio::time::sleep(Duration::from_secs(seconds)), |_| ())
        .then(|()| window::latest())
        .and_then(window::screenshot)
        .then(move |shot| {
            let (width, height) = (shot.size.width, shot.size.height);
            let mut bmp = Vec::with_capacity(54 + shot.rgba.len());
            let file_size = 54 + shot.rgba.len() as u32;
            bmp.extend_from_slice(b"BM");
            bmp.extend_from_slice(&file_size.to_le_bytes());
            bmp.extend_from_slice(&[0; 4]);
            bmp.extend_from_slice(&54u32.to_le_bytes());
            bmp.extend_from_slice(&40u32.to_le_bytes());
            bmp.extend_from_slice(&(width as i32).to_le_bytes());
            // Negative: rows from the top down, as the screenshot has them.
            bmp.extend_from_slice(&(-(height as i32)).to_le_bytes());
            bmp.extend_from_slice(&1u16.to_le_bytes());
            bmp.extend_from_slice(&32u16.to_le_bytes());
            bmp.extend_from_slice(&[0; 24]);
            for px in shot.rgba.as_chunks::<4>().0 {
                bmp.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
            match std::fs::write(&path, bmp) {
                Ok(()) => log::info!("saved a picture of the window to {path}"),
                Err(e) => log::warn!("couldn't save a picture of the window: {e}"),
            }
            Task::none()
        })
}
