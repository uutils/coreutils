// This file is part of the uutils coreutils package.
//
// For the full copyright and license information, please view the LICENSE
// file that was distributed with this source code.

// spell-checker:ignore (ToDO) tailable untailable stdlib kqueue Uncategorized unwatch

use crate::args::{FollowMode, Settings};
use crate::follow::files::{FileHandling, PathData};
use crate::paths::{Input, InputKind, MetadataExtTail, PathExtTail, stdin_is_regular};
use crate::{platform, text};
use notify::{RecommendedWatcher, RecursiveMode, Watcher, WatcherKind};
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, channel};
use uucore::display::Quotable;
use uucore::error::{UResult, USimpleError, set_exit_code};
#[cfg(target_os = "linux")]
use uucore::signals::ensure_stdout_not_broken;
use uucore::{translate, translate_text};

use uucore::show_error;

pub struct WatcherRx {
    watcher: Box<dyn Watcher>,
    receiver: Receiver<Result<notify::Event, notify::Error>>,
}

impl WatcherRx {
    fn new(
        watcher: Box<dyn Watcher>,
        receiver: Receiver<Result<notify::Event, notify::Error>>,
    ) -> Self {
        Self { watcher, receiver }
    }

    /// Wrapper for `notify::Watcher::watch` to also add the parent directory of `path` if necessary.
    fn watch_with_parent(&mut self, path: &Path) -> UResult<()> {
        let mut path = path.to_owned();
        #[cfg(target_os = "linux")]
        if path.is_file() {
            // The directory watch reports a write to a symlink's target under
            // the target's name, not the link's, so also watch the link: it is
            // another inode than the directory and nothing is reported twice.
            if path.is_symlink() {
                self.watch(&path, RecursiveMode::NonRecursive)?;
            }
            /*
            NOTE: Using the parent directory instead of the file is a workaround.
            This workaround follows the recommendation of the notify crate authors:
            > On some platforms, if the `path` is renamed or removed while being watched, behavior may
            > be unexpected. See discussions in [#165] and [#166]. If less surprising behavior is wanted
            > one may non-recursively watch the _parent_ directory as well and manage related events.
            NOTE: Adding both: file and parent results in duplicate/wrong events.
            Tested for notify::InotifyWatcher and for notify::PollWatcher.
            */
            if let Some(parent) = path.parent() {
                if parent.is_dir() {
                    path = parent.to_owned();
                } else {
                    path = PathBuf::from(".");
                }
            } else {
                return Err(USimpleError::new(
                    1,
                    translate!("tail-error-cannot-watch-parent-directory", "path" => path.quote()),
                ));
            }
        }
        if path.is_relative() {
            path = path.canonicalize()?;
        }

        // for syscalls: 2x "inotify_add_watch" ("filename" and ".") and 1x "inotify_rm_watch"
        self.watch(&path, RecursiveMode::NonRecursive)?;
        Ok(())
    }

    fn watch(&mut self, path: &Path, mode: RecursiveMode) -> UResult<()> {
        self.watcher
            .watch(path, mode)
            .map_err(|err| USimpleError::new(1, err.to_string()))
    }

    fn unwatch(&mut self, path: &Path) -> UResult<()> {
        self.watcher
            .unwatch(path)
            .map_err(|err| USimpleError::new(1, err.to_string()))
    }
}

pub struct Observer {
    /// Whether --retry was given on the command line
    pub retry: bool,

    /// The [`FollowMode`]
    pub follow: Option<FollowMode>,

    /// Indicates whether to use the fallback `polling` method instead of the
    /// platform specific event driven method. Since `use_polling` is subject to
    /// change during runtime it is moved out of [`Settings`].
    pub use_polling: bool,

    pub watcher_rx: Option<WatcherRx>,
    pub orphans: Vec<PathBuf>,
    pub files: FileHandling,

    pub pid: platform::Pid,

    /// Whether --debug already reported the switch to polling mode.
    reported_polling: bool,
}

impl Observer {
    pub fn new(
        retry: bool,
        follow: Option<FollowMode>,
        use_polling: bool,
        files: FileHandling,
        pid: platform::Pid,
    ) -> Self {
        let pid = if platform::supports_pid_checks(pid) {
            pid
        } else {
            0
        };

        Self {
            retry,
            follow,
            use_polling,
            watcher_rx: None,
            orphans: Vec::new(),
            files,
            pid,
            reported_polling: false,
        }
    }

    pub fn from(settings: &Settings) -> Self {
        Self::new(
            settings.retry,
            settings.follow,
            settings.use_polling,
            FileHandling::from(settings),
            settings.pid.unwrap_or_default(),
        )
    }

    pub fn add_path(
        &mut self,
        path: &Path,
        display_name: &str,
        reader: Option<Box<dyn BufRead>>,
        update_last: bool,
    ) -> UResult<()> {
        if self.follow.is_some() {
            let path = if path.is_relative() {
                std::env::current_dir()?.join(path)
            } else {
                path.to_owned()
            };
            let metadata = path.metadata().ok();
            self.files.insert(
                &path,
                PathData::new(reader, metadata, display_name, path.is_symlink()),
                update_last,
            );
        }

        Ok(())
    }

    pub fn add_bad_path(
        &mut self,
        path: &Path,
        display_name: &str,
        update_last: bool,
    ) -> UResult<()> {
        if self.retry && self.follow.is_some() {
            return self.add_path(path, display_name, None, update_last);
        }

        Ok(())
    }

    pub fn start(&mut self, settings: &Settings) -> UResult<()> {
        if settings.follow.is_none() {
            return Ok(());
        }

        let (tx, rx) = channel();

        /*
        Watcher is implemented per platform using the best implementation available on that
        platform. In addition to such event driven implementations, a polling implementation
        is also provided that should work on any platform.
        Linux / Android: inotify
        macOS: FSEvents / kqueue
        Windows: ReadDirectoryChangesWatcher
        FreeBSD / NetBSD / OpenBSD / DragonflyBSD: kqueue
        Fallback: polling every n seconds

        NOTE:
        We force the use of kqueue with: features=["macos_kqueue"].
        On macOS only `kqueue` is suitable for our use case because `FSEvents`
        waits for file close util it delivers a modify event. See:
        https://github.com/notify-rs/notify/issues/240
        */

        let watcher: Box<dyn Watcher>;
        let watcher_config = notify::Config::default()
            .with_poll_interval(settings.sleep_sec)
            /*
            NOTE: By enabling compare_contents, performance will be significantly impacted
            as all files will need to be read and hashed at each `poll_interval`.
            However, this is necessary to pass: "gnu/tests/tail-2/F-vs-rename.sh"
            */
            .with_compare_contents(true);
        if self.use_polling || RecommendedWatcher::kind() == WatcherKind::PollWatcher {
            self.use_polling = true; // We have to use polling because there's no supported backend
            watcher = Box::new(notify::PollWatcher::new(tx, watcher_config).unwrap());
        } else {
            let tx_clone = tx.clone();
            match RecommendedWatcher::new(tx, notify::Config::default()) {
                Ok(w) => watcher = Box::new(w),
                Err(e) if e.to_string().starts_with("Too many open files") => {
                    /*
                    NOTE: This ErrorKind is `Uncategorized`, but it is not recommended
                    to match an error against `Uncategorized`
                    NOTE: Could be tested with decreasing `max_user_instances`, e.g.:
                    `sudo sysctl fs.inotify.max_user_instances=64`
                    */
                    show_error!(
                        "{}",
                        translate!("tail-error-backend-cannot-be-used-too-many-files", "backend" => text::BACKEND)
                    );
                    set_exit_code(1);
                    self.use_polling = true;
                    watcher = Box::new(notify::PollWatcher::new(tx_clone, watcher_config).unwrap());
                }
                Err(e) => return Err(USimpleError::new(1, e.to_string())),
            }
        }

        self.watcher_rx = Some(WatcherRx::new(watcher, rx));
        self.init_files(&settings.inputs)?;

        Ok(())
    }

    pub fn follow_descriptor(&self) -> bool {
        self.follow == Some(FollowMode::Descriptor)
    }

    pub fn follow_name(&self) -> bool {
        self.follow == Some(FollowMode::Name)
    }

    pub fn follow_descriptor_retry(&self) -> bool {
        self.follow_descriptor() && self.retry
    }

    pub fn follow_name_retry(&self) -> bool {
        self.follow_name() && self.retry
    }

    fn init_files(&mut self, inputs: &Vec<Input>) -> UResult<()> {
        if let Some(watcher_rx) = &mut self.watcher_rx {
            for input in inputs {
                match input.kind() {
                    InputKind::Stdin => (),
                    InputKind::File(path) => {
                        #[cfg(all(unix, not(target_os = "linux")))]
                        if !path.is_file() {
                            continue;
                        }
                        let mut path = path.clone();
                        if path.is_relative() {
                            path = std::env::current_dir()?.join(path);
                        }

                        if path.is_tailable() {
                            // Add existing regular files to `Watcher` (InotifyWatcher).
                            watcher_rx.watch_with_parent(&path)?;
                        } else if let Some(active_parent) = path.parent().filter(|p| p.is_dir()) {
                            // If `path` is not a tailable file, add its parent to `Watcher`.
                            watcher_rx.watch(active_parent, RecursiveMode::NonRecursive)?;
                            // Add symlinks to orphans for retry polling (target may not exist)
                            if path.is_symlink() {
                                self.orphans.push(path);
                            }
                        } else {
                            // If there is no parent, add `path` to `orphans`.
                            self.orphans.push(path);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Open `path` again and, on Linux, watch the file it names now: a
    /// watch on a symlink follows the link when it is added, so one added
    /// before the link was changed still reports the old target.
    fn reopen(&mut self, path: &Path) -> UResult<()> {
        self.files.update_reader(path)?;
        #[cfg(target_os = "linux")]
        if path.is_symlink()
            && let Some(watcher_rx) = &mut self.watcher_rx
        {
            let _ = watcher_rx.unwatch(path);
            watcher_rx.watch(path, RecursiveMode::NonRecursive)?;
        }
        Ok(())
    }

    /// The directory holding `path` is gone, so no event will report the
    /// file coming back: poll for it instead.
    fn orphan_after_parent_removed(&mut self, path: &Path, settings: &Settings) {
        show_error!(
            "{}",
            translate!("tail-status-directory-containing-watched-file-removed")
        );
        show_error!(
            "{}",
            translate!("tail-status-backend-cannot-be-used-reverting-to-polling", "backend" => text::BACKEND)
        );
        if settings.debug && !self.reported_polling {
            self.reported_polling = true;
            show_error!("{}", translate!("tail-debug-using-polling-mode"));
        }
        self.orphans.push(path.to_owned());
        if let Some(watcher_rx) = &mut self.watcher_rx {
            let _ = watcher_rx.unwatch(path);
        }
    }

    /// A watched directory was removed. The removal of a followed file in it
    /// may have been handled while the directory still existed, so poll for
    /// the files it held that are not polled for yet.
    fn handle_parent_removed(&mut self, dir: &Path, settings: &Settings) {
        let lost: Vec<PathBuf> = self
            .files
            .keys()
            .filter(|p| p.parent() == Some(dir) && !self.orphans.contains(p))
            .cloned()
            .collect();
        for path in lost {
            self.files.reset_reader(&path);
            self.orphan_after_parent_removed(&path, settings);
        }
    }

    fn handle_existing_path(
        &mut self,
        path: &Path,
        display_name: &str,
        new_md: std::fs::Metadata,
        settings: &Settings,
        replaced_by_event: bool,
        from_rescan: bool,
    ) -> UResult<bool> {
        let (old_was_tailable, had_reader, replaced, got_truncated, replaced_by_symlink) = {
            let pd = self.files.get(path);
            // `metadata()` follows symlinks, so under --follow=name a
            // watched file swapped for a symlink would otherwise be
            // silently followed to its target, and is treated as
            // untailable instead. A path that already was a symlink
            // is followed to its target, as GNU does.
            let replaced_by_symlink = self.follow_name()
                && !pd.symlink
                && path
                    .symlink_metadata()
                    .is_ok_and(|m| m.file_type().is_symlink());
            let old_was_tailable = pd.metadata.as_ref().map(MetadataExtTail::is_tailable);
            let had_reader = pd.reader.is_some();
            let check_file_id =
                self.use_polling || (from_rescan && cfg!(unix) && self.follow_name());
            let replaced = replaced_by_event
                || (check_file_id
                    && pd
                        .metadata
                        .as_ref()
                        .is_some_and(|old| !old.file_id_eq(&new_md)));
            let got_truncated = match pd.metadata.as_ref() {
                Some(old) if !replaced => old.got_truncated(&new_md)?,
                _ => false,
            };
            (
                old_was_tailable,
                had_reader,
                replaced,
                got_truncated,
                replaced_by_symlink,
            )
        };

        let is_tailable = !replaced_by_symlink && new_md.is_tailable();
        let mut should_tail = false;
        let mut rewatched = false;

        if let Some(old_tailable) = old_was_tailable {
            if is_tailable {
                // The path was untailable (missing, or not a
                // regular file) and has become tailable again:
                // open the new file and read it from the start.
                if !old_tailable {
                    show_error!(
                        "{}",
                        translate!("tail-status-has-become-accessible", "file" => display_name.quote())
                    );
                    self.reopen(path)?;
                    rewatched = true;
                } else if !had_reader {
                    show_error!(
                        "{}",
                        translate!("tail-status-has-appeared-following-new-file", "file" => display_name.quote())
                    );
                    self.reopen(path)?;
                    rewatched = true;
                } else if replaced {
                    if from_rescan {
                        let _ = self.files.tail_file(path, settings.verbose)?;
                    }
                    show_error!(
                        "{}",
                        translate!("tail-status-has-been-replaced-following-new-file", "file" => display_name.quote())
                    );
                    self.reopen(path)?;
                    rewatched = true;
                } else if got_truncated {
                    // A file that has lost content is read again
                    // from offset zero, since shortening a log
                    // almost always means it was emptied outright.
                    show_error!(
                        "{}",
                        translate_text!("tail-status-file-truncated", "file" => display_name)
                    );
                    self.reopen(path)?;
                }
                should_tail = true;
            } else if old_tailable {
                if replaced_by_symlink {
                    show_error!(
                        "{}",
                        translate!("tail-status-replaced-with-untailable-symlink", "file" => display_name.quote())
                    );
                    self.files.reset_reader(path);
                } else if had_reader {
                    self.files.reset_reader(path);
                } else {
                    show_error!(
                        "{}",
                        translate!("tail-status-replaced-with-untailable-file", "file" => display_name.quote())
                    );
                }
            }
        } else if is_tailable {
            show_error!(
                "{}",
                translate!("tail-status-has-appeared-following-new-file", "file" => display_name.quote())
            );
            self.reopen(path)?;
            rewatched = true;
            should_tail = true;
        } else if settings.retry {
            if self.follow_descriptor() {
                show_error!(
                    "{}",
                    translate!("tail-status-replaced-with-untailable-file-giving-up", "file" => display_name.quote())
                );
                if let Some(watcher_rx) = &mut self.watcher_rx {
                    let _ = watcher_rx.watcher.unwatch(path);
                }
                self.files.remove(path);
                if self.files.no_files_remaining(settings) {
                    return Err(USimpleError::new(1, translate!("tail-no-files-remaining")));
                }
                return Ok(false);
            }
            show_error!(
                "{}",
                translate!("tail-status-replaced-with-untailable-file", "file" => display_name.quote())
            );
        }

        #[cfg(target_os = "linux")]
        if from_rescan
            && rewatched
            && !self.use_polling
            && let Some(watcher_rx) = &mut self.watcher_rx
        {
            let _ = watcher_rx.watch_with_parent(path);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = rewatched;

        self.files.update_metadata(path, Some(new_md));
        Ok(should_tail)
    }

    fn handle_missing_name_path(
        &mut self,
        path: &Path,
        display_name: &str,
        settings: &Settings,
        from_rescan: bool,
    ) -> UResult<()> {
        let (had_reader, was_tailable) = {
            let pd = self.files.get(path);
            (
                pd.reader.is_some(),
                pd.metadata
                    .as_ref()
                    .is_some_and(MetadataExtTail::is_tailable),
            )
        };

        if from_rescan {
            if !had_reader {
                if settings.retry
                    && !path.has_active_parent()
                    && !self.orphans.contains(&path.to_path_buf())
                {
                    self.orphan_after_parent_removed(path, settings);
                }
                return Ok(());
            }
            let _ = self.files.tail_file(path, settings.verbose)?;
        }

        if settings.retry {
            if was_tailable && had_reader {
                report_inaccessible(display_name);
            }
            if !path.has_active_parent() && !self.orphans.contains(&path.to_path_buf()) {
                self.orphan_after_parent_removed(path, settings);
            } else if path.is_symlink() && !self.orphans.contains(&path.to_path_buf()) {
                // The target of the link is gone, and nothing
                // reports the name it will come back under: poll
                // the link until it resolves again.
                self.orphans.push(path.to_path_buf());
            }
            self.files.reset_reader(path);
        } else {
            show_error!(
                "{}: {}",
                display_name,
                translate!("tail-no-such-file-or-directory")
            );
            self.files.reset_reader(path);
            if !self.files.files_remaining() {
                // GNU's tail exits here for both inotify and polling when
                // --follow=name is used without --retry and no files remain.
                return Err(USimpleError::new(1, translate!("tail-no-files-remaining")));
            }
        }
        Ok(())
    }

    fn rename_descriptor(&mut self, old_path: &Path, new_path: &Path) -> UResult<()> {
        let was_last = self.files.get_last().is_some_and(|last| last == old_path);
        let new_data = PathData::from_other_with_path(
            self.files.remove(old_path),
            new_path,
            self.files.nonblocking,
        );
        self.files.insert(new_path, new_data, was_last);

        // Unwatch old path and watch new path
        if let Some(watcher_rx) = &mut self.watcher_rx {
            let _ = watcher_rx.unwatch(old_path);
            watcher_rx.watch_with_parent(new_path)?;
        }
        Ok(())
    }

    #[cfg(unix)]
    fn find_renamed_descriptor(
        &self,
        old_path: &Path,
        old_md: &std::fs::Metadata,
    ) -> Option<(PathBuf, std::fs::Metadata)> {
        let parent = old_path.parent()?;
        let entries = std::fs::read_dir(parent).ok()?;
        for entry in entries.flatten() {
            let candidate = entry.path();
            if candidate == old_path || self.files.contains_key(&candidate) {
                continue;
            }
            if let Ok(md) = candidate.metadata()
                && old_md.file_id_eq(&md)
            {
                return Some((candidate, md));
            }
        }
        None
    }

    #[allow(clippy::cognitive_complexity)]
    fn handle_event(
        &mut self,
        event: &notify::Event,
        settings: &Settings,
    ) -> UResult<Vec<PathBuf>> {
        use notify::event::{
            CreateKind, DataChange, EventKind, MetadataKind, ModifyKind, RemoveKind, RenameMode,
        };

        let event_path = event.paths.first().unwrap();
        let mut paths: Vec<PathBuf> = vec![];
        let display_name = self.files.get(event_path).display_name.clone();

        match event.kind {
            // NOTE: `ModifyKind::Any` is emitted by the Windows `ReadDirectoryChangesW`
            // backend (for `FILE_ACTION_MODIFIED`) and by the macOS/BSD `kqueue` backend
            // (for `NOTE_WRITE`) whenever a watched file's contents change. Without it,
            // appends are never followed on those platforms (see GH issue #4827).
            // Linux inotify and the polling fallback report the more specific
            // `Modify(Data(..))`/`Modify(Metadata(..))` instead, so this is a no-op there.
            EventKind::Modify(
                ModifyKind::Any
                | ModifyKind::Metadata(MetadataKind::Any | MetadataKind::WriteTime)
                | ModifyKind::Data(DataChange::Any)
                | ModifyKind::Name(RenameMode::To),
            )
            | EventKind::Create(CreateKind::File | CreateKind::Folder | CreateKind::Any) => {
                if let Ok(new_md) = event_path.metadata() {
                    let replaced_by_event =
                        event.kind == EventKind::Modify(ModifyKind::Name(RenameMode::To));
                    if self.handle_existing_path(
                        event_path,
                        &display_name,
                        new_md,
                        settings,
                        replaced_by_event,
                        false,
                    )? {
                        paths.push(event_path.clone());
                    }
                } else if self.follow_descriptor() && self.files.get(event_path).reader.is_some() {
                    // The link no longer resolves, but the file it led to is
                    // still open and is what --follow=descriptor follows.
                    paths.push(event_path.clone());
                } else if event_path.is_symlink() && settings.retry {
                    // The link no longer resolves. Say so if it was being
                    // followed, and poll it until it resolves again.
                    if self.files.get(event_path).reader.is_some() {
                        report_inaccessible(&display_name);
                    }
                    self.files.reset_reader(event_path);
                    self.orphans.push(event_path.clone());
                }
            }
            EventKind::Remove(RemoveKind::File | RemoveKind::Any)
            | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => {
                if self.follow_name() {
                    self.handle_missing_name_path(event_path, &display_name, settings, false)?;
                } else if self.follow_descriptor_retry() {
                    // --retry only effective for the initial open
                    let _ = self.watcher_rx.as_mut().unwrap().unwatch(event_path);
                    self.files.remove(event_path);
                } else if self.use_polling && event.kind == EventKind::Remove(RemoveKind::Any) {
                    /*
                    BUG: The watched file was removed. Since we're using Polling, this
                    could be a rename. We can't tell because `notify::PollWatcher` doesn't
                    recognize renames properly.
                    Ideally we want to call seek to offset 0 on the file handle.
                    But because we only have access to `PathData::reader` as `BufRead`,
                    we cannot seek to 0 with `BufReader::seek_relative`.
                    Also because we don't have the new name, we cannot work around this
                    by simply reopening the file.
                    */
                }
            }
            EventKind::Modify(ModifyKind::Name(RenameMode::Both))
                /*
                NOTE: For `tail -f a`, keep tracking additions to b after `mv a b`
                (gnu/tests/tail-2/descriptor-vs-rename.sh)
                NOTE: The File/BufReader doesn't need to be updated.
                However, we need to update our `files.map`.
                This can only be done for inotify, because this EventKind does not
                trigger for the PollWatcher.
                BUG: As a result, there's a bug if polling is used:
                $ tail -f file_a ---disable-inotify
                $ mv file_a file_b
                $ echo A >> file_b
                $ echo A >> file_a
                The last append to file_a is printed, however this shouldn't be because
                after the "mv" tail should only follow "file_b".
                TODO: [2022-05; jhscheer] add test for this bug
                */

                if self.follow_descriptor() => {
                    let new_path = event.paths.last().unwrap();
                    self.rename_descriptor(event_path, new_path)?;
                    paths.push(new_path.clone());
                }
            _ => {}
        }
        Ok(paths)
    }

    /// Re-check every watched file after a notification queue overflow
    /// (`Flag::Rescan`), since create, remove, rename, or modify events may
    /// have been dropped by the kernel.
    fn rescan(&mut self, settings: &Settings) -> UResult<Vec<PathBuf>> {
        let tracked: Vec<PathBuf> = self
            .files
            .keys()
            .filter(|p| !p.is_stdin())
            .cloned()
            .collect();
        let mut paths = Vec::new();
        for path in tracked {
            if let Some(p) = self.rescan_path(&path, settings)? {
                paths.push(p);
            }
        }
        Ok(paths)
    }

    fn rescan_path(&mut self, path: &Path, settings: &Settings) -> UResult<Option<PathBuf>> {
        if self.follow_descriptor() {
            return self.rescan_descriptor_path(path, settings);
        }
        if !self.follow_name() {
            return Ok(None);
        }

        let display_name = self.files.get(path).display_name.clone();
        if let Ok(new_md) = path.metadata() {
            Ok(self
                .handle_existing_path(path, &display_name, new_md, settings, false, true)?
                .then(|| path.to_path_buf()))
        } else {
            self.handle_missing_name_path(path, &display_name, settings, true)?;
            Ok(None)
        }
    }

    fn rescan_descriptor_path(
        &mut self,
        path: &Path,
        settings: &Settings,
    ) -> UResult<Option<PathBuf>> {
        let (has_reader, display_name, old_md) = {
            let pd = self.files.get(path);
            (
                pd.reader.is_some(),
                pd.display_name.clone(),
                pd.metadata.clone(),
            )
        };
        if !has_reader {
            if self.retry
                && let Ok(new_md) = path.metadata()
            {
                return Ok(self
                    .handle_existing_path(path, &display_name, new_md, settings, false, true)?
                    .then(|| path.to_path_buf()));
            }
            return Ok(None);
        }

        if let Ok(new_md) = path.metadata()
            && old_md
                .as_ref()
                .is_none_or(|old| !cfg!(unix) || old.file_id_eq(&new_md))
        {
            if let Some(old_md) = &old_md
                && old_md.got_truncated(&new_md)?
            {
                show_error!(
                    "{}",
                    translate_text!("tail-status-file-truncated", "file" => display_name)
                );
                self.reopen(path)?;
            }
            self.files.update_metadata(path, Some(new_md));
            return Ok(Some(path.to_path_buf()));
        }

        // The file at `path` disappeared or was replaced by a different inode,
        // so a rename event may have been dropped during the overflow.
        // On Unix, look for the same inode in its parent directory so future
        // inotify events keep matching `self.files`.
        #[cfg(unix)]
        if let Some(old_md) = &old_md
            && let Some((new_path, entry_md)) = self.find_renamed_descriptor(path, old_md)
        {
            let truncated = old_md.got_truncated(&entry_md)?;
            self.rename_descriptor(path, &new_path)?;
            if truncated {
                show_error!(
                    "{}",
                    translate_text!("tail-status-file-truncated", "file" => display_name)
                );
                self.reopen(&new_path)?;
            }
            self.files.update_metadata(&new_path, Some(entry_md));
            return Ok(Some(new_path));
        }

        // The descriptor is no longer at `path` (e.g. moved to another
        // directory or unlinked while still open), so path-based events will
        // not arrive for it; poll its open reader in the follow loop.
        if !self.orphans.contains(&path.to_path_buf()) {
            self.orphans.push(path.to_path_buf());
        }
        Ok(Some(path.to_path_buf()))
    }
}

/// A followed name that no longer leads to a file.
fn report_inaccessible(display_name: &str) {
    show_error!(
        "{} {}: {}",
        display_name.quote(),
        translate!("tail-become-inaccessible"),
        translate!("tail-no-such-file-or-directory")
    );
}

/// Report the follow implementation in use, for --debug.
fn print_follow_mode(observer: &Observer, settings: &Settings) {
    // Without a regular file (e.g. only devices or FIFOs) there is nothing to
    // be notified about: following by name polls, by descriptor blocks.
    // Stdin is classified by what fd 0 refers to.
    let no_regular_file = settings.inputs.iter().all(|input| match input.kind() {
        InputKind::File(path) => path.metadata().is_ok_and(|md| !md.is_file()),
        InputKind::Stdin => !stdin_is_regular(),
    });
    let mode = if observer.use_polling || (no_regular_file && observer.follow_name()) {
        translate!("tail-debug-using-polling-mode")
    } else if no_regular_file {
        translate!("tail-debug-using-blocking-mode")
    } else {
        translate!("tail-debug-using-notification-mode")
    };
    show_error!("{mode}");
}

#[allow(clippy::cognitive_complexity)]
pub fn follow(mut observer: Observer, settings: &Settings) -> UResult<()> {
    if observer.files.no_files_remaining(settings) && !observer.files.only_stdin_remaining() {
        return Err(USimpleError::new(1, translate!("tail-no-files-remaining")));
    }

    if settings.debug {
        print_follow_mode(&observer, settings);
    }

    let process = platform::ProcessChecker::new(observer.pid);

    let mut timeout_counter = 0;

    // main follow loop
    loop {
        let mut _read_some = false;

        // If `--pid=p`, tail checks whether process p
        // is alive at least every `--sleep-interval=N` seconds
        if settings.follow.is_some() && observer.pid != 0 && process.is_dead() {
            // p is dead, tail will also terminate
            break;
        }

        // For `-F` we need to poll if an orphan path becomes available during runtime.
        // If a path becomes an orphan during runtime, it will be added to orphans.
        // To be able to differentiate between the cases of test_retry8 and test_retry9,
        // here paths will not be removed from orphans if the path becomes available.
        if observer.follow_name_retry() {
            for new_path in &observer.orphans {
                // Use metadata() directly instead of exists() + metadata().unwrap()
                // to avoid a TOCTOU race where the file is removed between the two calls.
                if let Ok(md) = new_path.metadata() {
                    let pd = observer.files.get(new_path);
                    if md.is_tailable() && pd.reader.is_none() {
                        show_error!(
                            "{}",
                            translate!("tail-status-has-appeared-following-new-file", "file" => pd.display_name.quote())
                        );
                        observer.files.update_metadata(new_path, Some(md));
                        observer.files.update_reader(new_path)?;
                        _read_some = observer.files.tail_file(new_path, settings.verbose)?;
                        observer
                            .watcher_rx
                            .as_mut()
                            .unwrap()
                            .watch_with_parent(new_path)?;
                    }
                }
            }
        }

        // With  -f, sleep for approximately N seconds (default 1.0) between iterations;
        // We wake up if Notify sends an Event or if we wait more than `sleep_sec`.
        let rx_result = observer
            .watcher_rx
            .as_mut()
            .unwrap()
            .receiver
            .recv_timeout(settings.sleep_sec);

        if rx_result.is_ok() {
            timeout_counter = 0;
        }

        let mut paths = vec![]; // Paths worth checking for new content to print
        let mut needs_rescan = false;

        // Helper closure to process a single event
        let process_event = |observer: &mut Observer,
                             event: notify::Event,
                             settings: &Settings,
                             paths: &mut Vec<PathBuf>,
                             needs_rescan: &mut bool|
         -> UResult<()> {
            if event.need_rescan() {
                *needs_rescan = true;
            } else if event
                .paths
                .first()
                .is_some_and(|path| observer.files.contains_key(path))
            {
                // Handle Event if it is about a path that we are monitoring
                let new_paths = observer.handle_event(&event, settings)?;
                for p in new_paths {
                    if !paths.contains(&p) {
                        paths.push(p);
                    }
                }
            } else if observer.follow_name_retry()
                && event.kind == notify::EventKind::Remove(notify::event::RemoveKind::Folder)
                && let Some(dir) = event.paths.first()
            {
                observer.handle_parent_removed(dir, settings);
            }
            Ok(())
        };

        match rx_result {
            Ok(Ok(event)) => {
                process_event(
                    &mut observer,
                    event,
                    settings,
                    &mut paths,
                    &mut needs_rescan,
                )?;

                // Drain any additional pending events to batch them together.
                // This prevents redundant headers when multiple inotify events
                // are queued (e.g., after resuming from SIGSTOP).
                // Multiple iterations with spin_loop hints give the notify
                // background thread chances to deliver pending events.
                for _ in 0..100 {
                    while let Ok(Ok(event)) =
                        observer.watcher_rx.as_mut().unwrap().receiver.try_recv()
                    {
                        process_event(
                            &mut observer,
                            event,
                            settings,
                            &mut paths,
                            &mut needs_rescan,
                        )?;
                    }
                    // Use both yield and spin hint for broader CPU support
                    std::thread::yield_now();
                    std::hint::spin_loop();
                }
            }
            Ok(Err(notify::Error {
                kind: notify::ErrorKind::Io(ref e),
                paths,
            })) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Some(event_path) = paths.first().filter(|p| observer.files.contains_key(p)) {
                    let _ = observer
                        .watcher_rx
                        .as_mut()
                        .unwrap()
                        .watcher
                        .unwatch(event_path);
                }
            }
            Ok(Err(notify::Error {
                kind: notify::ErrorKind::MaxFilesWatch,
                ..
            })) => {
                return Err(USimpleError::new(
                    1,
                    translate!("tail-error-backend-resources-exhausted", "backend" => text::BACKEND),
                ));
            }
            Ok(Err(e)) => {
                return Err(USimpleError::new(
                    1,
                    translate!("tail-error-notify-error", "error" => e),
                ));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                timeout_counter += 1;
                // Check if stdout pipe is still open
                #[cfg(target_os = "linux")]
                if let Ok(false) = ensure_stdout_not_broken() {
                    return Ok(());
                }
            }
            Err(e) => {
                return Err(USimpleError::new(
                    1,
                    translate!("tail-error-recv-timeout-error", "error" => e),
                ));
            }
        }

        if needs_rescan {
            for p in observer.rescan(settings)? {
                if !paths.contains(&p) {
                    paths.push(p);
                }
            }
        }

        if observer.use_polling && settings.follow.is_some() {
            // Consider all files to potentially have new content.
            // This is a workaround because `Notify::PollWatcher`
            // does not recognize the "renaming" of files.
            paths = observer.files.keys().cloned().collect::<Vec<_>>();
        } else if observer.follow_descriptor() {
            for p in &observer.orphans {
                if observer.files.contains_key(p) && !paths.contains(p) {
                    paths.push(p.clone());
                }
            }
        }

        // main print loop
        for path in &paths {
            _read_some = observer.files.tail_file(path, settings.verbose)?;
        }

        if timeout_counter == settings.max_unchanged_stats {
            /*
            TODO: [2021-10; jhscheer] implement timeout_counter for each file.
            `--max-unchanged-stats=n` counts per file, not once for the whole run:
            a name that goes n polls (5 by default) without changing should be
            re-opened and its device and inode compared against the handle still
            held for it, which is how the swap behind a rotated log is noticed.
            Only the polling path needs this, and only when following by name.
            */
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File, OpenOptions};
    #[cfg(unix)]
    use std::io::Write;
    use std::io::{BufReader, Read};
    use std::time::{Duration, SystemTime};

    fn observe_file(
        observer: &mut Observer,
        path: &Path,
        display_name: &str,
        initial_expected: &str,
    ) {
        let mut reader = BufReader::new(File::open(path).unwrap());
        let mut initial = String::new();
        reader.read_to_string(&mut initial).unwrap();
        assert_eq!(initial, initial_expected);
        observer
            .add_path(path, display_name, Some(Box::new(reader)), false)
            .unwrap();
    }

    fn read_to_string(observer: &mut Observer, path: &Path) -> String {
        let mut buf = String::new();
        observer
            .files
            .get_mut(path)
            .reader
            .as_mut()
            .unwrap()
            .read_to_string(&mut buf)
            .unwrap();
        buf
    }

    #[cfg(unix)]
    #[test]
    fn rescan_reopens_rotated_file_under_follow_name() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("log.txt");
        let rotated = dir.path().join("log.txt.old");
        fs::write(&file, "before\n").unwrap();

        let settings = Settings {
            follow: Some(FollowMode::Name),
            retry: true,
            ..Settings::default()
        };
        let mut observer = Observer::from(&settings);
        observe_file(&mut observer, &file, "log.txt", "before\n");

        fs::rename(&file, &rotated).unwrap();
        fs::write(&file, "after\n").unwrap();

        let paths = observer.rescan(&settings).unwrap();
        assert_eq!(paths, vec![file.clone()]);
        assert_eq!(read_to_string(&mut observer, &file), "after\n");
    }

    #[test]
    fn rescan_handles_missing_and_reappeared_file_under_follow_name_retry() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("log.txt");
        fs::write(&file, "first\n").unwrap();

        let settings = Settings {
            follow: Some(FollowMode::Name),
            retry: true,
            ..Settings::default()
        };
        let mut observer = Observer::from(&settings);
        observe_file(&mut observer, &file, "log.txt", "first\n");

        fs::remove_file(&file).unwrap();
        let paths = observer.rescan(&settings).unwrap();
        assert!(paths.is_empty());
        assert!(observer.files.get(&file).reader.is_none());

        fs::write(&file, "second\n").unwrap();
        let paths = observer.rescan(&settings).unwrap();
        assert_eq!(paths, vec![file.clone()]);
        assert_eq!(read_to_string(&mut observer, &file), "second\n");
    }

    #[test]
    fn rescan_missing_file_without_retry() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("gone.txt");
        let kept = dir.path().join("kept.txt");
        fs::write(&missing, "one\n").unwrap();
        fs::write(&kept, "two\n").unwrap();

        let settings = Settings {
            follow: Some(FollowMode::Name),
            retry: false,
            ..Settings::default()
        };
        let mut observer = Observer::from(&settings);
        observe_file(&mut observer, &missing, "gone.txt", "one\n");
        observe_file(&mut observer, &kept, "kept.txt", "two\n");

        // Removing one of two files resets only that reader and keeps going.
        fs::remove_file(&missing).unwrap();
        let paths = observer.rescan(&settings).unwrap();
        assert_eq!(paths, vec![kept.clone()]);
        assert!(observer.files.get(&missing).reader.is_none());
        assert!(observer.files.get(&kept).reader.is_some());

        // Removing the last remaining file errors out without --retry.
        fs::remove_file(&kept).unwrap();
        assert!(observer.rescan(&settings).is_err());
        assert!(observer.files.get(&kept).reader.is_none());
    }

    #[test]
    fn rescan_reopens_truncated_file_under_follow_name() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("log.txt");
        fs::write(&file, "a longer initial line\n").unwrap();
        OpenOptions::new()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(2))
            .unwrap();

        let settings = Settings {
            follow: Some(FollowMode::Name),
            retry: false,
            ..Settings::default()
        };
        let mut observer = Observer::from(&settings);
        observe_file(&mut observer, &file, "log.txt", "a longer initial line\n");

        fs::write(&file, "short\n").unwrap();
        let paths = observer.rescan(&settings).unwrap();
        assert_eq!(paths, vec![file.clone()]);
        assert_eq!(read_to_string(&mut observer, &file), "short\n");
    }

    #[test]
    fn rescan_descriptor_reopens_truncated_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("log.txt");
        fs::write(&file, "initial longer content\n").unwrap();
        OpenOptions::new()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(2))
            .unwrap();

        let settings = Settings {
            follow: Some(FollowMode::Descriptor),
            retry: false,
            ..Settings::default()
        };
        let mut observer = Observer::from(&settings);
        observe_file(&mut observer, &file, "log.txt", "initial longer content\n");

        fs::write(&file, "new\n").unwrap();
        let paths = observer.rescan(&settings).unwrap();
        assert_eq!(paths, vec![file.clone()]);
        assert_eq!(read_to_string(&mut observer, &file), "new\n");
    }

    #[cfg(unix)]
    #[test]
    fn rescan_descriptor_remaps_same_dir_rename_and_follows_appends() {
        let dir = tempfile::tempdir().unwrap();
        let old_path = dir.path().join("a.txt");
        let new_path = dir.path().join("b.txt");
        fs::write(&old_path, "first\n").unwrap();

        let settings = Settings {
            follow: Some(FollowMode::Descriptor),
            retry: false,
            ..Settings::default()
        };
        let mut observer = Observer::from(&settings);
        observe_file(&mut observer, &old_path, "a.txt", "first\n");

        // Simulate a rename + replacement whose events were dropped in overflow.
        fs::rename(&old_path, &new_path).unwrap();
        fs::write(&old_path, "unrelated\n").unwrap();
        OpenOptions::new()
            .append(true)
            .open(&new_path)
            .unwrap()
            .write_all(b"second\n")
            .unwrap();

        let paths = observer.rescan(&settings).unwrap();
        assert_eq!(paths, vec![new_path.clone()]);
        assert!(!observer.files.contains_key(&old_path));
        assert!(observer.files.contains_key(&new_path));
        assert_eq!(observer.files.get(&new_path).display_name, "a.txt");
        assert_eq!(read_to_string(&mut observer, &new_path), "second\n");

        // Subsequent appends to the renamed file are still tracked under new_path.
        OpenOptions::new()
            .append(true)
            .open(&new_path)
            .unwrap()
            .write_all(b"third\n")
            .unwrap();
        assert_eq!(read_to_string(&mut observer, &new_path), "third\n");
    }

    #[cfg(unix)]
    #[test]
    fn rescan_descriptor_polls_file_moved_to_another_directory() {
        let dir1 = tempfile::tempdir().unwrap();
        let dir2 = tempfile::tempdir().unwrap();
        let old_path = dir1.path().join("a.txt");
        let moved_path = dir2.path().join("b.txt");
        fs::write(&old_path, "first\n").unwrap();

        let settings = Settings {
            follow: Some(FollowMode::Descriptor),
            retry: false,
            ..Settings::default()
        };
        let mut observer = Observer::from(&settings);
        observe_file(&mut observer, &old_path, "a.txt", "first\n");

        fs::rename(&old_path, &moved_path).unwrap();
        OpenOptions::new()
            .append(true)
            .open(&moved_path)
            .unwrap()
            .write_all(b"after-move\n")
            .unwrap();

        let paths = observer.rescan(&settings).unwrap();
        assert_eq!(paths, vec![old_path.clone()]);
        assert!(observer.orphans.contains(&old_path));
        assert_eq!(read_to_string(&mut observer, &old_path), "after-move\n");
    }
}
