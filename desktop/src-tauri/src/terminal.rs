use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::Path,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU64, Ordering},
    },
};
use tauri::{AppHandle, Emitter};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct Session {
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    child: Box<dyn Child + Send + Sync>,
}

/// Owns every live PTY. The frontend addresses sessions by id.
#[derive(Default)]
pub struct TerminalManager {
    sessions: Mutex<HashMap<String, Session>>,
}

#[derive(Clone, Serialize)]
pub struct TerminalOpened {
    pub id: String,
    pub title: String,
    pub shell: String,
}

#[derive(Clone, Serialize)]
struct TerminalOutput {
    id: String,
    data: Vec<u8>,
}

#[derive(Clone, Serialize)]
struct TerminalExit {
    id: String,
}

impl TerminalManager {
    pub fn open(
        self: &Arc<Self>,
        app: &AppHandle,
        cwd: &Path,
        kind: &str,
        rows: u16,
        cols: u16,
    ) -> Result<TerminalOpened, String> {
        if !cwd.is_dir() {
            return Err("Project folder is not available".into());
        }
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| error.to_string())?;
        let (mut command, shell) = shell_command(kind, cwd);
        command.cwd(cwd);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        let child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| error.to_string())?;
        drop(pair.slave);
        let mut reader = pair
            .master
            .try_clone_reader()
            .map_err(|error| error.to_string())?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|error| error.to_string())?;
        let id = format!("terminal-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed));
        let title = cwd
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Terminal".into());
        let session = Session {
            writer,
            master: pair.master,
            child,
        };
        self.sessions
            .lock()
            .map_err(|_| "Terminal state is unavailable".to_string())?
            .insert(id.clone(), session);

        let app = app.clone();
        let thread_id = id.clone();
        let manager: Weak<TerminalManager> = Arc::downgrade(self);
        std::thread::spawn(move || {
            let mut buffer = [0u8; 65536];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read) => {
                        let payload = TerminalOutput {
                            id: thread_id.clone(),
                            data: buffer[..read].to_vec(),
                        };
                        if app.emit("terminal-output", payload).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            if let Some(manager) = manager.upgrade() {
                manager.reap(&thread_id);
            }
            let _ = app.emit("terminal-exit", TerminalExit { id: thread_id });
        });

        Ok(TerminalOpened { id, title, shell })
    }

    pub fn write(&self, id: &str, data: &str) -> Result<(), String> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| "Terminal state is unavailable".to_string())?;
        let session = sessions
            .get_mut(id)
            .ok_or_else(|| "Terminal is not running".to_string())?;
        session
            .writer
            .write_all(data.as_bytes())
            .map_err(|error| error.to_string())?;
        session.writer.flush().map_err(|error| error.to_string())
    }

    pub fn resize(&self, id: &str, rows: u16, cols: u16) -> Result<(), String> {
        let sessions = self
            .sessions
            .lock()
            .map_err(|_| "Terminal state is unavailable".to_string())?;
        let session = sessions
            .get(id)
            .ok_or_else(|| "Terminal is not running".to_string())?;
        session
            .master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|error| error.to_string())
    }

    pub fn close(&self, id: &str) -> Result<(), String> {
        let session = self
            .sessions
            .lock()
            .map_err(|_| "Terminal state is unavailable".to_string())?
            .remove(id);
        if let Some(mut session) = session {
            let _ = session.child.kill();
        }
        Ok(())
    }

    fn reap(&self, id: &str) {
        let session = self
            .sessions
            .lock()
            .ok()
            .and_then(|mut sessions| sessions.remove(id));
        if let Some(mut session) = session {
            let _ = session.child.try_wait();
        }
    }
}

fn shell_command(kind: &str, cwd: &Path) -> (CommandBuilder, String) {
    #[cfg(target_os = "windows")]
    {
        return match kind {
            "ubuntu" => {
                let mut command = CommandBuilder::new("wsl.exe");
                command.arg("-d");
                command.arg("Ubuntu");
                command.arg("--cd");
                command.arg(cwd.as_os_str());
                (command, "Ubuntu (WSL)".into())
            }
            "cmd" => (CommandBuilder::new("cmd.exe"), "Command Prompt".into()),
            "pwsh" => {
                let mut command = CommandBuilder::new("pwsh.exe");
                command.arg("-NoLogo");
                (command, "PowerShell 7".into())
            }
            _ => {
                let mut command = CommandBuilder::new("powershell.exe");
                command.arg("-NoLogo");
                (command, "Windows PowerShell".into())
            }
        };
    }
    #[cfg(target_os = "macos")]
    {
        let _ = kind;
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let mut command = CommandBuilder::new(&shell);
        command.arg("-l");
        return (command, "Terminal".into());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = kind;
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
        let mut command = CommandBuilder::new(&shell);
        command.arg("-l");
        return (command, "Terminal".into());
    }
    #[allow(unreachable_code)]
    {
        let _ = (kind, cwd);
        (CommandBuilder::new("sh"), "Terminal".into())
    }
}
