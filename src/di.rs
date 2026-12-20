use crate::commands::{
    CmdAdd, CmdDump, CmdInit, CmdLoad, CmdMigrate, CmdRead, CmdStats, CmdStatus, CmdSummarize,
    CmdSync,
};
use crate::entry::key_manager::DiariaKeyManager;
use crate::entry::repository::{DiariaEntryRepository, DiariaMetaRepository};
use crate::util::clock::Clock;
use crate::util::dialogue_editor::DialogueEditor;
use crate::util::entry_selector::EntrySelector;
use crate::util::environment::Environment;
use crate::util::file_system::FileSystem;
use crate::util::git_runner::GitRunner;
use crate::util::password::PasswordService;
use crate::util::stdout_printer::UserOutput;

mod adapters;

use adapters::{
    DiariaFsRepository, FsKeyManager, RealDialogueEditor, RealEntrySelector, RealFileSystem,
    RealGitRunner, RealUserOutput, SystemClock, SystemEnvironment, TerminalPasswordService,
};

/// The composition root: the single place that decides which concrete
/// implementation backs each dependency in a production build. Tests wire
/// their own mocks directly through each command's `new`.
pub struct Di;

impl Di {
    fn entry_repo() -> Box<dyn DiariaEntryRepository> {
        Box::new(DiariaFsRepository::new(Self::user_output(), Self::clock()))
    }

    fn meta_repo() -> Box<dyn DiariaMetaRepository> {
        Box::new(DiariaFsRepository::new(Self::user_output(), Self::clock()))
    }

    fn environment() -> Box<dyn Environment> {
        Box::new(SystemEnvironment)
    }

    fn clock() -> Box<dyn Clock> {
        Box::new(SystemClock)
    }

    fn password() -> Box<dyn PasswordService> {
        Box::new(TerminalPasswordService::new(Self::environment()))
    }

    fn user_output() -> Box<dyn UserOutput> {
        Box::new(RealUserOutput)
    }

    fn file_system() -> Box<dyn FileSystem> {
        Box::new(RealFileSystem)
    }

    fn dialogue_editor() -> Box<dyn DialogueEditor> {
        Box::new(RealDialogueEditor)
    }

    fn entry_selector() -> Box<dyn EntrySelector> {
        Box::new(RealEntrySelector)
    }

    fn key_manager() -> Box<dyn DiariaKeyManager> {
        Box::new(FsKeyManager::new(Self::meta_repo(), Self::password()))
    }

    pub fn init() -> CmdInit {
        CmdInit::new(Self::meta_repo(), Self::password(), Self::user_output())
    }

    pub fn add() -> CmdAdd {
        CmdAdd::new(
            Self::entry_repo(),
            Self::key_manager(),
            Self::file_system(),
            Self::dialogue_editor(),
            Self::user_output(),
        )
    }

    pub fn read() -> CmdRead {
        CmdRead::new(
            Self::entry_repo(),
            Self::key_manager(),
            Self::user_output(),
            Self::entry_selector(),
        )
    }

    pub fn stats() -> CmdStats {
        CmdStats::new(Self::entry_repo(), Self::user_output(), Self::clock())
    }

    pub fn status() -> CmdStatus {
        CmdStatus::new(Self::meta_repo(), Self::entry_repo(), Self::user_output())
    }

    pub fn load() -> CmdLoad {
        CmdLoad::new(
            Self::entry_repo(),
            Self::key_manager(),
            Self::file_system(),
            Self::user_output(),
        )
    }

    pub fn migrate() -> CmdMigrate {
        CmdMigrate::new(Self::meta_repo(), Self::password(), Self::user_output())
    }

    pub fn dump() -> CmdDump {
        CmdDump::new(
            Self::entry_repo(),
            Self::key_manager(),
            Self::file_system(),
            Self::user_output(),
        )
    }

    fn git_runner() -> Box<dyn GitRunner> {
        Box::new(RealGitRunner)
    }

    pub fn sync() -> CmdSync {
        CmdSync::new(Self::meta_repo(), Self::git_runner(), Self::user_output())
    }

    pub fn summarize() -> CmdSummarize {
        CmdSummarize::new(
            Self::entry_repo(),
            Self::key_manager(),
            Self::user_output(),
            Self::clock(),
        )
    }
}
