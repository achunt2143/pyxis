//! A scripted `Backend`: records every call and answers from fields the test
//! sets. Also what `pyxis-carina --fake` runs, so the menu can be tried (and
//! screenshotted) on a machine with no Pyxis disk.

use std::collections::HashMap;

use crate::backend::*;

/// One call the machine made, in order. Secrets are kept so tests can check
/// the right text arrived; nothing prints them.
#[derive(Clone, Debug, PartialEq)]
pub enum Call {
    Slots,
    DataState,
    UnlockData,
    AuthMode,
    BootSlot(String),
    Reset,
    Erase,
    Fsck,
    UsbDevices,
    CopyFiles(String),
    FindImage(String),
    Reinstall(String),
    BootLogs(LogSource),
    CheckPassword(String),
    RootShell,
    Reboot,
    PowerOff,
}

pub struct FakeBackend {
    pub slots: Vec<Slot>,
    pub data: DataState,
    /// The LUKS passphrase, when the data is encrypted.
    pub passphrase: Option<String>,
    pub auth: AuthMode,
    pub password: String,
    /// Wrong passwords before the fake starts saying `Wait`.
    pub max_attempts: u32,
    pub wrong_so_far: u32,
    pub usb: Vec<UsbDevice>,
    pub image: Option<InstallImage>,
    pub logs: Vec<String>,
    pub fsck: FsckOutcome,
    /// What the shell reports when it ends.
    pub shell_end: ShellEnd,
    pub calls: Vec<Call>,
    failures: HashMap<&'static str, Error>,
}

impl FakeBackend {
    /// Two slots (the second did not start), plain data, two USB drives with
    /// an install image, password `pyxis` for `geckouser`.
    pub fn demo() -> Self {
        FakeBackend {
            slots: vec![
                Slot {
                    version: "0.7.1".into(),
                    entry_id: "pyxis_0.7.1.efi".into(),
                    file: "pyxis_0.7.1+0-3.efi".into(),
                    tries_left: Some(0),
                    bad: true,
                    is_default: false,
                },
                Slot {
                    version: "0.7.0".into(),
                    entry_id: "pyxis_0.7.0.efi".into(),
                    file: "pyxis_0.7.0.efi".into(),
                    tries_left: None,
                    bad: false,
                    is_default: true,
                },
            ],
            data: DataState::Open,
            passphrase: None,
            auth: AuthMode::Password { user: "geckouser".into() },
            password: "pyxis".into(),
            max_attempts: 5,
            wrong_so_far: 0,
            usb: vec![
                UsbDevice { path: "/dev/sdb1".into(), name: "BACKUP".into(), size_bytes: 64_000_000_000, fs: "exfat".into() },
                UsbDevice { path: "/dev/sdc1".into(), name: "PYXIS".into(), size_bytes: 16_000_000_000, fs: "vfat".into() },
            ],
            image: Some(InstallImage { version: "0.7.1".into(), size_bytes: 1_800_000_000 }),
            logs: [
                "Dec 05 09:12:01 pyxis systemd[1]: Started pyxis-echo.service.",
                "Dec 05 09:12:03 pyxis pyxis-evo[412]: output DP-1 1920x1080",
                "Dec 05 09:12:09 pyxis pyxis-health-check[500]: waiting for shell-first-paint",
                "Dec 05 09:14:09 pyxis pyxis-health-check[500]: shell did not paint within 120 s",
                "Dec 05 09:14:09 pyxis systemd[1]: pyxis-health-check.service: Failed.",
            ]
            .map(String::from)
            .to_vec(),
            fsck: FsckOutcome::Clean,
            shell_end: ShellEnd::Returned,
            calls: Vec::new(),
            failures: HashMap::new(),
        }
    }

    /// Makes the data a locked LUKS volume until `unlock_data(pass)`.
    pub fn lock_data(&mut self, pass: &str) {
        self.data = DataState::Locked;
        self.passphrase = Some(pass.to_string());
    }

    /// Makes the named backend method fail (`"erase_everything"`, ...).
    pub fn fail(&mut self, method: &'static str, e: Error) {
        self.failures.insert(method, e);
    }

    fn check(&self, method: &'static str) -> Result<()> {
        match self.failures.get(method) {
            Some(e) => Err(e.clone()),
            None => Ok(()),
        }
    }
}

impl Backend for FakeBackend {
    fn slots(&mut self) -> Result<Vec<Slot>> {
        self.calls.push(Call::Slots);
        self.check("slots")?;
        Ok(self.slots.clone())
    }

    fn data_state(&mut self) -> Result<DataState> {
        self.calls.push(Call::DataState);
        self.check("data_state")?;
        Ok(self.data.clone())
    }

    fn unlock_data(&mut self, passphrase: &str) -> Result<()> {
        self.calls.push(Call::UnlockData);
        self.check("unlock_data")?;
        match &self.passphrase {
            Some(p) if p == passphrase => {
                self.data = DataState::Open;
                Ok(())
            }
            Some(_) => Err(Error::refused("That passphrase did not unlock your files.")),
            None => Ok(()),
        }
    }

    fn auth_mode(&mut self) -> Result<AuthMode> {
        self.calls.push(Call::AuthMode);
        self.check("auth_mode")?;
        // The account list is on the files: locked files hide it (dev mode
        // needs no list).
        if self.data == DataState::Locked && self.auth != AuthMode::Dev {
            return Ok(AuthMode::Locked);
        }
        Ok(self.auth.clone())
    }

    fn boot_slot(&mut self, entry_id: &str) -> Result<()> {
        self.calls.push(Call::BootSlot(entry_id.to_string()));
        self.check("boot_slot")
    }

    fn reset_keep_files(&mut self, report: Report) -> Result<Summary> {
        self.calls.push(Call::Reset);
        self.check("reset_keep_files")?;
        report(Progress::new("Clearing settings and accounts", Some(0.5)));
        report(Progress::new("Clearing installed apps", Some(1.0)));
        Ok(Summary { lines: vec!["Your files and apps' data were kept.".into()] })
    }

    fn erase_everything(&mut self, report: Report) -> Result<Summary> {
        self.calls.push(Call::Erase);
        self.check("erase_everything")?;
        report(Progress::new("Wiping the disk", Some(0.5)));
        report(Progress::new("Making a new empty disk", Some(1.0)));
        self.data = DataState::Open;
        Ok(Summary { lines: vec!["The disk is empty.".into()] })
    }

    fn fsck_data(&mut self, report: Report) -> Result<FsckReport> {
        self.calls.push(Call::Fsck);
        self.check("fsck_data")?;
        report(Progress::new("Checking", Some(0.5)));
        Ok(FsckReport { outcome: self.fsck.clone(), detail: "pyxis-data: 4211/61056 files".into() })
    }

    fn usb_devices(&mut self) -> Result<Vec<UsbDevice>> {
        self.calls.push(Call::UsbDevices);
        self.check("usb_devices")?;
        Ok(self.usb.clone())
    }

    fn copy_files_to_usb(&mut self, dev: &UsbDevice, report: Report) -> Result<Summary> {
        self.calls.push(Call::CopyFiles(dev.path.clone()));
        self.check("copy_files_to_usb")?;
        report(Progress::new("Copying", Some(0.5)));
        Ok(Summary { lines: vec![format!("Copied to {}, in the folder Pyxis-backup-2026-12-05.", dev.name)] })
    }

    fn find_install_image(&mut self, dev: &UsbDevice) -> Result<InstallImage> {
        self.calls.push(Call::FindImage(dev.path.clone()));
        self.check("find_install_image")?;
        self.image
            .clone()
            .ok_or_else(|| Error::refused("No Pyxis install files were found on this drive."))
    }

    fn reinstall_from_usb(&mut self, dev: &UsbDevice, report: Report) -> Result<Summary> {
        self.calls.push(Call::Reinstall(dev.path.clone()));
        self.check("reinstall_from_usb")?;
        report(Progress::new("Checking the install files", Some(0.1)));
        report(Progress::new("Writing Pyxis", Some(0.9)));
        Ok(Summary { lines: vec!["Pyxis 0.7.1 was written over the copy that did not start.".into()] })
    }

    fn boot_logs(&mut self, source: LogSource, max_lines: usize) -> Result<Vec<String>> {
        self.calls.push(Call::BootLogs(source));
        self.check("boot_logs")?;
        let n = self.logs.len();
        Ok(self.logs[n.saturating_sub(max_lines)..].to_vec())
    }

    fn check_password(&mut self, password: &str) -> Result<PasswordCheck> {
        self.calls.push(Call::CheckPassword(password.to_string()));
        self.check("check_password")?;
        if self.wrong_so_far >= self.max_attempts {
            return Ok(PasswordCheck::Wait { seconds: 30 });
        }
        if password == self.password {
            self.wrong_so_far = 0;
            return Ok(PasswordCheck::Granted);
        }
        self.wrong_so_far += 1;
        if self.wrong_so_far >= self.max_attempts {
            Ok(PasswordCheck::Wait { seconds: 30 })
        } else {
            Ok(PasswordCheck::Wrong { attempts_left: self.max_attempts - self.wrong_so_far })
        }
    }

    fn root_shell(&mut self) -> Result<ShellEnd> {
        self.calls.push(Call::RootShell);
        self.check("root_shell")?;
        Ok(self.shell_end)
    }

    fn reboot(&mut self) -> Result<()> {
        self.calls.push(Call::Reboot);
        self.check("reboot")
    }

    fn power_off(&mut self) -> Result<()> {
        self.calls.push(Call::PowerOff);
        self.check("power_off")
    }
}
