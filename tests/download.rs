use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Output};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use tempfile::TempDir;

fn run(directory: &TempDir, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_samuget-cli"))
        .arg("--data-dir")
        .arg(directory.path().join("state"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn direct_download_gets_the_filename_and_payload_from_one_response() {
    let directory = TempDir::new().unwrap();
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/attachment", server.local_addr().unwrap());
    let folder = directory.path().to_str().unwrap();
    let added = run(
        &directory,
        &["add-to", &url, folder, "--name-from-response"],
    );
    assert!(added.status.success(), "{added:?}");
    server.set_nonblocking(true).unwrap();
    assert_eq!(
        server.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    server.set_nonblocking(false).unwrap();

    let handled = thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let request = read_request(&mut stream);
        assert!(request.starts_with("GET /attachment "));
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Disposition: attachment; filename=actual.zip\r\nContent-Length: 4\r\nConnection: close\r\n\r\ndata").unwrap();
        server
    });
    let result = run(&directory, &["run", "1"]);
    assert!(result.status.success(), "{result:?}");
    let server = handled.join().unwrap();
    server.set_nonblocking(true).unwrap();
    assert_eq!(
        server.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(
        fs::read(directory.path().join("actual.zip")).unwrap(),
        b"data"
    );
    assert!(!directory.path().join("attachment").exists());
}

#[test]
fn keeps_five_unique_recent_folders_and_reads_the_legacy_path() {
    let directory = TempDir::new().unwrap();
    let state = directory.path().join("state");
    fs::create_dir(&state).unwrap();
    let history = state.join("last-download-folder.json");
    let legacy = directory.path().join("legacy");
    fs::write(&history, serde_json::to_vec(&legacy).unwrap()).unwrap();

    let folder = |id| directory.path().join(format!("folder-{id}"));
    let add = |folder: &std::path::Path, name: &str| {
        let path = folder.join(name);
        let added = run(
            &directory,
            &[
                "add",
                "https://example.invalid/file.zip",
                path.to_str().unwrap(),
            ],
        );
        assert!(added.status.success(), "{added:?}");
    };
    let read = || -> Vec<std::path::PathBuf> {
        serde_json::from_slice(&fs::read(&history).unwrap()).unwrap()
    };

    add(&folder(0), "first.zip");
    assert_eq!(read(), [folder(0), legacy]);
    for id in 1..=5 {
        add(&folder(id), "first.zip");
    }
    add(&folder(2), "second.zip");
    assert_eq!(
        read(),
        [folder(2), folder(5), folder(4), folder(3), folder(1)]
    );
}

#[test]
fn can_add_and_finish_another_task_while_a_transfer_is_open() {
    let directory = TempDir::new().unwrap();
    let first = TcpListener::bind("127.0.0.1:0").unwrap();
    let second = TcpListener::bind("127.0.0.1:0").unwrap();
    let first_url = format!("http://{}/first.txt", first.local_addr().unwrap());
    let second_url = format!("http://{}/second.txt", second.local_addr().unwrap());
    let (ready, started) = mpsc::channel();
    let (release, finish) = mpsc::channel();
    let server = thread::spawn(move || {
        let (mut first_stream, _) = first.accept().unwrap();
        read_request(&mut first_stream);
        ready.send(()).unwrap();
        // Keep the first response open while a different task is added and downloaded.
        let second_server = thread::spawn(move || {
            let (mut stream, _) = second.accept().unwrap();
            read_request(&mut stream);
            respond(&mut stream, "second");
        });
        let overlapped = finish.recv_timeout(Duration::from_secs(5)).is_ok();
        respond(&mut first_stream, "first");
        second_server.join().unwrap();
        assert!(overlapped, "second task was blocked by the first download");
    });

    let first_path = directory.path().join("first.txt");
    let second_path = directory.path().join("second.txt");
    assert!(
        run(
            &directory,
            &["add", &first_url, first_path.to_str().unwrap()]
        )
        .status
        .success()
    );
    thread::scope(|scope| {
        let running = scope.spawn(|| run(&directory, &["run", "1"]));
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        let added = run(
            &directory,
            &["add", &second_url, second_path.to_str().unwrap()],
        );
        let completed = run(&directory, &["run", "2"]);
        let _ = release.send(());
        assert!(added.status.success(), "{added:?}");
        assert!(completed.status.success(), "{completed:?}");
        assert!(running.join().unwrap().status.success());
    });
    server.join().unwrap();
    assert_eq!(fs::read(first_path).unwrap(), b"first");
    assert_eq!(fs::read(second_path).unwrap(), b"second");
    let listing = run(&directory, &["list"]);
    assert_eq!(
        String::from_utf8(listing.stdout)
            .unwrap()
            .matches("已完成")
            .count(),
        2
    );
}

fn read_request(socket: &mut std::net::TcpStream) -> String {
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        socket.read_exact(&mut byte).unwrap();
        request.push(byte[0]);
    }
    String::from_utf8(request).unwrap()
}

fn respond(socket: &mut std::net::TcpStream, body: &str) {
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}

#[test]
fn signed_download_with_a_query_filename_uses_only_one_request() {
    let directory = TempDir::new().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let path = "/download?key=a%2Fb&name=%E6%B8%AC%E8%A9%A6+%2B.zip&expiry=9999999999&sign=test";
    let url = format!("http://{}{path}", listener.local_addr().unwrap());
    let folder = directory.path().to_str().unwrap();

    let added = run(&directory, &["add-to", &url, folder]);
    assert!(added.status.success(), "{added:?}");
    let task_file = directory.path().join("state").join("tasks.json");
    let mut tasks: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read(&task_file).unwrap()).unwrap();
    let referer = "https://example.com/download-page";
    tasks[0]["referer"] = serde_json::Value::String(referer.into());
    fs::write(task_file, serde_json::to_vec(&tasks).unwrap()).unwrap();

    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock,
        "adding a signed task must not access the source"
    );
    listener.set_nonblocking(false).unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read_request(&mut stream);
        assert_eq!(
            request.lines().next().unwrap(),
            format!("GET {path} HTTP/1.1")
        );
        assert!(
            request
                .lines()
                .any(|line| line == format!("referer: {referer}"))
        );
        respond(&mut stream, "test");
    });

    let downloaded = run(&directory, &["run", "1"]);
    assert!(downloaded.status.success(), "{downloaded:?}");
    server.join().unwrap();
    assert_eq!(
        fs::read(directory.path().join("測試 +.zip")).unwrap(),
        b"test"
    );
}

#[test]
fn downloads_a_saved_task_in_a_new_process() {
    let directory = TempDir::new().unwrap();
    let output = directory.path().join("download.txt");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/download.txt", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        read_request(&mut socket);
        respond(&mut socket, "hello");
    });

    assert!(
        run(&directory, &["add", &url, output.to_str().unwrap()])
            .status
            .success()
    );
    fs::write(&output, b"existing").unwrap();
    assert!(!run(&directory, &["run", "1"]).status.success());
    assert_eq!(fs::read(&output).unwrap(), b"existing");
    fs::remove_file(&output).unwrap();

    let result = run(&directory, &["run", "1"]);
    assert!(result.status.success(), "{:?}", result);
    server.join().unwrap();
    assert_eq!(fs::read(&output).unwrap(), b"hello");
    let listing = run(&directory, &["list"]);
    assert!(
        String::from_utf8(listing.stdout)
            .unwrap()
            .contains("已完成")
    );
}
