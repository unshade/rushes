//! Connection between the open window and `rushes mcp`, which are separate programs.
//!
//! It is a local socket that only the user's own programs can reach, never the network. Each
//! connection carries one line of JSON in each direction.

use std::{
    env,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::Duration,
};

use anyhow::{Context, bail};
use directories::ProjectDirs;
use interprocess::local_socket::{
    GenericFilePath, ListenerOptions, Name, Stream, ToFsName, traits::ListenerExt,
    traits::Stream as _,
};
use rushes_engine::{Incoming, Reply, Request, Snapshot};
use rushes_gui::Wake;
use serde::{Deserialize, Serialize};

/// Longest accepted line, far more than any project needs.
const MAX_LINE: u64 = 64 * 1024 * 1024;
/// The window answers between two redraws, unless something is very wrong.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Serialize, Deserialize)]
struct Answer {
    project_file: PathBuf,
    reply: Reply,
}

/// Where the window listens. `RUSHES_SOCKET` replaces it, for tests.
pub(crate) fn address() -> anyhow::Result<PathBuf> {
    if let Some(address) = env::var_os("RUSHES_SOCKET") {
        return Ok(address.into());
    }
    let folders = ProjectDirs::from("", "", "rushes").context("the system has no data folder")?;
    let folder = folders.runtime_dir().unwrap_or(folders.data_local_dir());
    Ok(folder.join("window").join("socket"))
}

/// Receives requests for the window showing `project_file`, and wakes it up for each one.
pub(crate) fn listen(
    address: &Path,
    project_file: PathBuf,
    wake: Wake,
) -> anyhow::Result<Receiver<Incoming>> {
    if Stream::connect(name(address)?).is_ok() {
        bail!("another rushes window is open: the AI is connected to that one");
    }
    if !cfg!(windows) {
        let folder = address.parent().context("the socket has no folder")?;
        create_private_folder(folder)?;
    }
    let listener = ListenerOptions::new()
        .name(name(address)?)
        // The file of a window that crashed. A living one was detected above.
        .try_overwrite(true)
        .create_sync()
        .context("cannot connect to the AI")?;
    let (requests, incoming) = channel();
    let wake = std::sync::Arc::new(wake);
    // Ends with the program.
    thread::spawn(move || {
        for stream in listener.incoming().filter_map(Result::ok) {
            let (requests, project_file, wake) =
                (requests.clone(), project_file.clone(), wake.clone());
            thread::spawn(move || {
                // A program that leaves too early is not the window's problem.
                let _ = answer(stream, &requests, project_file, &wake);
            });
        }
    });
    Ok(incoming)
}

fn answer(
    stream: Stream,
    requests: &Sender<Incoming>,
    project_file: PathBuf,
    wake: &Wake,
) -> anyhow::Result<()> {
    let mut stream = BufReader::new(stream);
    let request: Request = serde_json::from_str(&read_line(&mut stream)?)?;
    let (reply, answer) = channel();
    requests.send(Incoming { request, reply })?;
    wake();
    let reply = answer
        .recv_timeout(PATIENCE)
        .unwrap_or_else(|_| Err("the window did not answer in time".to_owned()));
    let answer = Answer {
        project_file,
        reply,
    };
    write_line(stream.get_mut(), &answer)
}

/// Sends a request to the open window. Returns its project file and its state.
pub(crate) fn ask(address: &Path, request: &Request) -> anyhow::Result<(PathBuf, Snapshot)> {
    let stream = Stream::connect(name(address)?).map_err(|_| {
        anyhow::anyhow!(
            "no rushes window is open. Ask the user to open one: rushes open <project file>"
        )
    })?;
    let mut stream = BufReader::new(stream);
    write_line(stream.get_mut(), request)?;
    let answer: Answer = serde_json::from_str(&read_line(&mut stream)?)?;
    let snapshot = answer.reply.map_err(anyhow::Error::msg)?;
    Ok((answer.project_file, snapshot))
}

fn read_line(stream: &mut impl BufRead) -> io::Result<String> {
    let mut line = String::new();
    stream.take(MAX_LINE).read_line(&mut line)?;
    Ok(line)
}

fn write_line(stream: &mut impl Write, value: &impl Serialize) -> anyhow::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    stream.flush()?;
    Ok(())
}

fn name(address: &Path) -> io::Result<Name<'static>> {
    if cfg!(windows) {
        // Windows has no socket files. The address contains the user's name, hence one per user.
        let mut hasher = DefaultHasher::new();
        address.hash(&mut hasher);
        let pipe = format!(r"\\.\pipe\rushes-{:016x}", hasher.finish());
        PathBuf::from(pipe).to_fs_name::<GenericFilePath>()
    } else {
        address.to_owned().to_fs_name::<GenericFilePath>()
    }
}

/// Other users of the computer must not reach the socket.
fn create_private_folder(folder: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../examples/chablais.json");

    fn window(address: &Path) -> anyhow::Result<Receiver<Incoming>> {
        listen(address, "/videos/project.json".into(), Box::new(|| {}))
    }

    #[test]
    fn a_request_reaches_the_window_and_the_reply_comes_back() {
        let folder = tempfile::tempdir().unwrap();
        let address = folder.path().join("window/socket");
        assert!(
            ask(&address, &Request::Read)
                .unwrap_err()
                .to_string()
                .contains("rushes open")
        );

        let requests = window(&address).unwrap();
        thread::spawn(move || {
            for (count, Incoming { request, reply }) in (0..).zip(requests) {
                assert_eq!(request, Request::Read);
                let _ = reply.send(Ok(Snapshot {
                    project: serde_json::from_str(EXAMPLE).unwrap(),
                    revision: count,
                    is_saved: true,
                    timeline: rushes_domain::TimelineId("short".into()),
                    playhead: 12,
                    selected: None,
                }));
            }
        });

        for count in 0..3 {
            let (file, snapshot) = ask(&address, &Request::Read).unwrap();
            assert_eq!(file, Path::new("/videos/project.json"));
            assert_eq!((snapshot.revision, snapshot.playhead), (count, 12));
        }
    }

    #[test]
    fn a_second_window_does_not_take_the_place_of_the_first() {
        let folder = tempfile::tempdir().unwrap();
        let address = folder.path().join("window/socket");
        let _first = window(&address).unwrap();

        let error = window(&address).unwrap_err();

        assert!(error.to_string().contains("another rushes window"));
    }

    #[cfg(unix)]
    #[test]
    fn other_users_cannot_reach_the_socket_and_a_leftover_is_replaced() {
        use std::os::unix::{fs::PermissionsExt, net::UnixListener};
        let folder = tempfile::tempdir().unwrap();
        let address = folder.path().join("window/socket");
        std::fs::create_dir(folder.path().join("window")).unwrap();
        drop(UnixListener::bind(&address).unwrap());
        assert!(address.exists());

        window(&address).unwrap();

        let details = std::fs::metadata(folder.path().join("window")).unwrap();
        assert_eq!(details.permissions().mode() & 0o777, 0o700);
    }
}
