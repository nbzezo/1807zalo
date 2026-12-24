//! Streaming downloads over a loopback server.

use tokio::io::AsyncWriteExt;
use zalo_rust::gui::test_api::stream_response_to_unique_file;

fn unique_temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "1807zalo_stream_test_{}_{}_{}",
        tag,
        std::process::id(),
        zalo_rust::login::unix_now()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn stream_response_to_unique_file_writes_multi_chunk_and_deduplicates_name() {
    let payload: Vec<u8> = (0..(256 * 1024)).map(|i| (i % 251) as u8).collect();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server_payload = payload.clone();
    let server = tokio::spawn(async move {
        for _ in 0..2 {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut req_buf = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut sock, &mut req_buf).await;
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                server_payload.len()
            );
            sock.write_all(header.as_bytes()).await.unwrap();
            for part in server_payload.chunks(16 * 1024) {
                sock.write_all(part).await.unwrap();
            }
            sock.shutdown().await.unwrap();
        }
    });

    let dir = unique_temp_dir("ok");
    let client = reqwest::Client::new();
    let url = format!("http://{addr}/file.bin");

    let mut resp1 = client.get(&url).send().await.unwrap();
    let (name1, path1) =
        stream_response_to_unique_file(&mut resp1, dir.clone(), "report.pdf".into())
            .await
            .unwrap();
    assert_eq!(name1, "report.pdf");
    assert_eq!(std::fs::read(&path1).unwrap(), payload);

    let mut resp2 = client.get(&url).send().await.unwrap();
    let (name2, path2) =
        stream_response_to_unique_file(&mut resp2, dir.clone(), "report.pdf".into())
            .await
            .unwrap();
    assert_eq!(name2, "report (1).pdf");
    assert_eq!(std::fs::read(&path2).unwrap(), payload);

    server.await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn stream_response_to_unique_file_removes_partial_file_on_truncated_stream() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut req_buf = [0u8; 1024];
        let _ = tokio::io::AsyncReadExt::read(&mut sock, &mut req_buf).await;
        let header = "HTTP/1.1 200 OK\r\nContent-Length: 500000\r\nConnection: close\r\n\r\n";
        sock.write_all(header.as_bytes()).await.unwrap();
        sock.write_all(&vec![b'A'; 4096]).await.unwrap();
        let _ = sock.shutdown().await;
    });

    let dir = unique_temp_dir("truncated");
    let client = reqwest::Client::new();
    let mut resp = client
        .get(format!("http://{addr}/broken.bin"))
        .send()
        .await
        .unwrap();
    let res = stream_response_to_unique_file(&mut resp, dir.clone(), "broken.bin".into()).await;
    assert!(res.is_err(), "truncated HTTP body must return error");

    let leftover: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert!(
        leftover.is_empty(),
        "partial download file must be cleaned up on stream error, found: {leftover:?}"
    );

    server.await.unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
