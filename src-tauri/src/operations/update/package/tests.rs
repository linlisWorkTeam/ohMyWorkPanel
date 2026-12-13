use super::*;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn offer(url: &str, bytes: &[u8]) -> Release {
    Release {
        version: "3.1.0".into(),
        notes: None,
        url: Some(url.into()),
        digest: Some(format!("{:x}", Sha256::digest(bytes))),
    }
}

async fn fixture(bytes: Vec<u8>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let name = Platform::current().unwrap().filename("3.1.0");
    let url = format!("http://{}/{name}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0; 2048];
        let n = stream.read(&mut request).await.unwrap();
        assert!(request[..n].starts_with(format!("GET /{name} ").as_bytes()));
        let headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        );
        stream.write_all(headers.as_bytes()).await.unwrap();
        stream.write_all(&bytes).await.unwrap();
    });
    url
}

#[tokio::test]
async fn binds_offer_and_rechecks_one_time_install_path() {
    let mut state = Session::default();
    let bytes = vec![42; 1_000_000];
    let url = fixture(bytes.clone()).await;
    let release = offer(&url, &bytes);
    let hash = release.digest.as_deref();
    assert!(state.download(&url, hash).await.is_err());
    state.replace(Some(release.clone()));
    assert!(state.download(&url, None).await.is_err());
    assert!(state.download(&url, Some(&"a".repeat(64))).await.is_err());
    assert!(state
        .download("https://other.invalid/setup.exe", hash)
        .await
        .is_err());
    let path = state.download(&url, hash).await.unwrap();
    assert!(state.download(&url, hash).await.is_err());
    assert!(state.claim("other").is_err());
    let package = state.claim(&path).unwrap();
    assert!(state.claim(&path).is_err());
    assert_eq!(std::fs::read(package.path()).unwrap(), bytes);
    drop(package);
    assert!(!std::path::Path::new(&path).exists());
}

#[tokio::test]
async fn reject_changed_bytes_replaced_offer_and_bad_digest() {
    for replace in [false, true] {
        let mut state = Session::default();
        let bytes = vec![21; 1_000_000];
        let url = fixture(bytes.clone()).await;
        let release = offer(&url, &bytes);
        state.replace(Some(release.clone()));
        let path = state
            .download(&url, release.digest.as_deref())
            .await
            .unwrap();
        if replace {
            state.replace(None);
        } else {
            std::fs::write(&path, vec![22; bytes.len()]).unwrap();
        }
        assert!(state.claim(&path).is_err());
        assert!(!std::path::Path::new(&path).exists());
    }
    let mut state = Session::default();
    let url = fixture(vec![23; 1_000_000]).await;
    let bad = offer(&url, b"expected");
    state.replace(Some(bad.clone()));
    assert!(state.download(&url, bad.digest.as_deref()).await.is_err());
    assert!(state.staged.is_none());
}
