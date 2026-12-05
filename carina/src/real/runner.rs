//! Running commands, behind a trait so the real backend's command lines can be
//! tested with a script instead of a disk.

use std::{
    io::{self, Write},
    process::{Command, Stdio},
};

#[derive(Clone, Debug, Default)]
pub struct Output {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.status == 0
    }

    /// The last non-empty line of stderr, else stdout: what to show a person.
    pub fn last_line(&self) -> String {
        self.stderr
            .lines()
            .rev()
            .chain(self.stdout.lines().rev())
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .to_string()
    }
}

pub trait Runner: Send {
    /// Runs `prog args`, feeding `stdin` if given. Err only when the program
    /// could not be started; a non-zero exit is an `Output`.
    fn run(&mut self, prog: &str, args: &[&str], stdin: Option<&[u8]>) -> io::Result<Output>;
}

/// Runs the real thing.
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&mut self, prog: &str, args: &[&str], stdin: Option<&[u8]>) -> io::Result<Output> {
        let mut cmd = Command::new(prog);
        cmd.args(args)
            .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // Plain messages: we show some of them to people.
            .env("LC_ALL", "C");
        let mut child = cmd.spawn()?;
        if let (Some(data), Some(mut pipe)) = (stdin, child.stdin.take()) {
            // The program may exit without reading; that is its answer, not ours.
            let _ = pipe.write_all(data);
        }
        let out = child.wait_with_output()?;
        Ok(Output {
            status: out.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }
}

/// For tests: records every command, answers from rules, default success.
#[derive(Default)]
pub struct ScriptRunner {
    /// `prog arg arg ...` of every call, in order.
    pub log: Vec<String>,
    /// Stdin given to each call (`None` if none), parallel to `log`.
    pub stdin: Vec<Option<Vec<u8>>>,
    /// (prefix of the command line, answer). First match wins.
    rules: Vec<(String, Output)>,
}

impl ScriptRunner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Commands starting with `prefix` answer `out`, every time (replacing an
    /// earlier rule for the same prefix).
    pub fn when(&mut self, prefix: &str, out: Output) -> &mut Self {
        self.rules.retain(|(p, _)| p != prefix);
        self.rules.push((prefix.to_string(), out));
        self
    }

    pub fn when_stdout(&mut self, prefix: &str, stdout: &str) -> &mut Self {
        self.when(prefix, Output { status: 0, stdout: stdout.into(), stderr: String::new() })
    }

    pub fn when_fails(&mut self, prefix: &str, status: i32, stderr: &str) -> &mut Self {
        self.when(prefix, Output { status, stdout: String::new(), stderr: stderr.into() })
    }

    pub fn rules_clear(&mut self) {
        self.rules.clear();
    }

    pub fn ran(&self, prefix: &str) -> bool {
        self.log.iter().any(|l| l.starts_with(prefix))
    }

    pub fn position(&self, prefix: &str) -> Option<usize> {
        self.log.iter().position(|l| l.starts_with(prefix))
    }
}

impl Runner for ScriptRunner {
    fn run(&mut self, prog: &str, args: &[&str], stdin: Option<&[u8]>) -> io::Result<Output> {
        let line = std::iter::once(prog).chain(args.iter().copied()).collect::<Vec<_>>().join(" ");
        self.log.push(line.clone());
        self.stdin.push(stdin.map(<[u8]>::to_vec));
        for (prefix, out) in &self.rules {
            if line.starts_with(prefix.as_str()) {
                return Ok(out.clone());
            }
        }
        Ok(Output::default())
    }
}
